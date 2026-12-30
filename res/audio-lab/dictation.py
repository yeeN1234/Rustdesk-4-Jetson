"""Compare synthetic phrases with in-process Windows dictation. No audio device, no transcript files."""
import argparse
import csv
import os
from pathlib import Path
import re
import subprocess
import unicodedata

for key in ("OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS", "OMP_NUM_THREADS"):
    os.environ[key] = "1"

from speech import encode, synthetic_signals
import numpy as np
from scipy.signal import resample_poly


DIGITS = "zero one two three four five six seven eight nine".split()
ZH_DIGITS = str.maketrans("零一二三四五六七八九", "0123456789")
COLUMNS = ("language", "speed", "peak_dbfs", "packet_ms", "kbps", "policy", "reference_units",
           "recognized_units", "edits", "edits_vs_pcm", "error_rate_pct")
MODES = ((0, 0, "pcm"), (10, 0, "complete"), (10, 96, "complete"), (5, 96, "complete"),
         (5, 128, "complete"), (10, 96, "zero"), (10, 96, "plc"), (5, 96, "zero"),
         (5, 96, "plc"), (0, 0, "repeat"))


def tokens(text, language):
    value = unicodedata.normalize("NFKC", text).casefold()
    if language == "zh-TW":
        return [ch for ch in value.translate(ZH_DIGITS) if ch.isalnum()]
    if language == "en-US":
        return [DIGITS[int(w)] if w.isdigit() else w for w in re.findall("[a-z]+|[0-9]", value)]
    raise ValueError("Unknown test language")


def edits(expected, actual):
    # Unit-cost insertions, deletions and substitutions.
    previous = list(range(len(actual) + 1))
    for i, target in enumerate(expected, 1):
        now = [i]
        for j, output in enumerate(actual, 1):
            now.append(min(previous[j] + 1, now[j - 1] + 1, previous[j - 1] + (target != output)))
        previous = now
    return previous[-1]


def recognize(helper, lang, samples):
    pcm = resample_poly(samples, 1, 3)
    # Silence is the same for every path, and no automatic level normalization.
    pcm = np.pad(pcm, (4800, 12800))
    data = np.clip(np.rint(pcm * 32768), -32768, 32767).astype("<i2")
    result = subprocess.run([str(helper), lang], input=data.tobytes(), capture_output=True, timeout=90)
    if result.returncode:
        raise ValueError(f"Local dictation failed for {lang}, code {result.returncode}")
    return tokens(result.stdout.decode("utf8"), lang)


def match_level(decoded, source_peak_dbfs, target_peak_dbfs=-6):
    # Offline sensitivity check only. Model a 16-bit sample boundary first,
    # then apply the known calibration gain. No speaker, AGC or live route.
    permitted = {-6: (-6, -24, -42), -12: (-12, -36)}
    if source_peak_dbfs not in permitted.get(target_peak_dbfs, ()):
        raise ValueError("Uncalibrated test level")
    quantized = np.clip(np.rint(decoded * 32768), -32768, 32767) / 32768
    scaled = quantized * 10. ** ((target_peak_dbfs - source_peak_dbfs) / 20)
    if not np.isfinite(scaled).all() or np.max(np.abs(scaled)) >= 1:
        raise ValueError("Out of range level-matched test")
    return scaled


def run(root, helper, level_match=False):
    rows = []
    modes = (*MODES[:4], MODES[-1]) if level_match else MODES
    phrases = Path(__file__).resolve().parent
    for lang, speed, level, signal in synthetic_signals(root):
        expected = tokens((phrases / f"phrase.{lang}.txt").read_text(encoding="utf-8-sig"), lang)
        if not expected:
            raise ValueError("Empty phrase")
        for step, rate, policy in modes:
            if not step:
                decoded = signal[:-120]
            else:
                reference, decoded, *_ = encode(root, signal, step, rate, policy)
                if not np.array_equal(signal[:-120], reference):
                    raise ValueError("Inconsistent timing across conditions")
            if level_match:
                decoded = match_level(decoded, level)
            output = recognize(helper, lang, decoded)
            if policy == "pcm":
                clean = output
            count = edits(expected, output)
            rows.append((lang, speed, level, step, rate, policy, len(expected), len(output),
                         count, edits(clean, output), round(count * 100 / len(expected), 4)))
        print("Completed", lang, speed, level, len(modes), "cases", flush=True)
    if len(rows) != 12 * len(modes):
        raise ValueError("Incomplete trial")
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("codec_folder", type=Path)
    parser.add_argument("dictation_exe", type=Path)
    parser.add_argument("report", type=Path)
    parser.add_argument("--level-match", action="store_true", help="Calibrate only the offline score input")
    args = parser.parse_args()
    if args.report.exists() or args.report.suffix.lower() != ".csv":
        parser.error("Specify a new CSV output")
    records = run(args.codec_folder.resolve(), args.dictation_exe.resolve(), args.level_match)
    with args.report.open("x", encoding="ascii", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(COLUMNS)
        writer.writerows(records)
