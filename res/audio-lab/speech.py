"""Offline comparisons of the synthetic TTS references, with no microphone access."""
import csv
import hashlib
import os
from pathlib import Path
import subprocess
import sys

for key in ("OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS", "OMP_NUM_THREADS"):
    os.environ[key] = "1"
import numpy as np
from scipy.io import wavfile
from scipy.signal import resample_poly


def require(test, reason):
    if not test:
        raise ValueError(reason)


def get_stoi(path):
    # A pure Python PyPI wheel can be imported in place, without installing.
    expected = "e277b671663d26d35a2416c9c8010a74084e6c3970354506398051a554896939"
    require(hashlib.sha256(path.read_bytes()).hexdigest() == expected, "Expected pystoi 0.4.1 wheel")
    sys.path.insert(0, str(path.resolve()))
    from pystoi import stoi
    return stoi


def encode(root, signal, step, bitrate, policy):
    cmd = [str(root / "codec.exe"), str(step * 48), str(bitrate * 1000), policy]
    p = subprocess.run(cmd, input=signal.astype("<f4").tobytes(), capture_output=True, check=True)
    delay, packets, size, _, _, _ = map(int, p.stderr.split())
    audio = np.frombuffer(p.stdout, dtype="<f4").astype("float64")
    require(len(signal) == len(audio) == packets * step * 48 and delay == 120,
            "Inconsistent Opus output or lookahead")
    reference = signal[:-delay]
    audio = audio[delay:]
    require(np.isfinite(audio).all() and np.any(audio), "Invalid test output")

    return reference, audio, size, packets


def measure(root, signal, step, bitrate, policy, stoi):
    reference, audio, size, packets = encode(root, signal, step, bitrate, policy)

    def rms(a):
        return np.sqrt(np.mean(a * a))
    gain = 20 * np.log10(rms(audio) / rms(reference))
    snr = 20 * np.log10(rms(reference) / rms(audio - reference))
    # Both metrics operate at 10 kHz. Use the package's own resampling.
    standard = stoi(reference, audio, 48_000, extended=False)
    extended = stoi(reference, audio, 48_000, extended=True)
    require(np.isfinite([gain, snr, standard, extended]).all(), "Non-finite result")
    return (step, bitrate, policy, round(size * 8 / (packets * step), 2),
            round(gain, 4), round(snr, 3), round(standard, 6), round(extended, 6))


def synthetic_signals(root):
    for lang in ("zh-TW", "en-US"):
        for speed in (0, 4):
            rate, raw = wavfile.read(root / f"tts-{lang}-{speed}.wav")
            require(raw.ndim == 1 and len(raw) > rate * 3 and np.any(raw), "Invalid TTS source")
            ref = resample_poly(raw.astype("float64"), 48_000, rate)
            ref = np.pad(ref / np.max(np.abs(ref)), (0, -len(ref) % 480))
            for level in (-6, -24, -42):
                synthetic = ref * (10. ** (level / 20.))
                yield lang, speed, level, synthetic


def main():
    root = Path(sys.argv[1]).resolve()
    stoi = get_stoi(Path(sys.argv[2]))
    cases = [(10, 0, "complete"), (10, 96, "complete"),
             (5, 96, "complete"), (5, 128, "complete"),
             (10, 96, "zero"), (10, 96, "plc"), (5, 96, "zero"), (5, 96, "plc")]
    rows = []
    for lang, speed, level, synthetic in synthetic_signals(root):
        for step, bitrate, policy in cases:
            row = measure(root, synthetic, step, bitrate, policy, stoi)
            rows.append((lang, speed, level, *row))
        print(lang, speed, level, len(rows), flush=True)
    with (root / "speech.csv").open("w", encoding="ascii", newline="") as dst:
        writer = csv.writer(dst)
        writer.writerow(("language rate_setting peak_dbfs packet_ms requested_kbps policy "
                         "opus_kbps gain_db snr_db stoi estoi").split())
        writer.writerows(rows)


if __name__ == "__main__":
    main()
