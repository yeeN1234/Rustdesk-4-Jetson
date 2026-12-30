"""Lag-aligned waveform and spectrum comparisons. No speech or device recording."""
import csv
from pathlib import Path
import subprocess
import sys

import numpy as np
import scipy.io.wavfile as wav
import scipy.signal as sig

ROOT = Path(sys.argv[1]).resolve()
RATE = 48000


def db(v):
    return 20 * np.log10(np.maximum(v, 1.e-12))


def power(x):
    return np.sqrt(np.mean(x ** 2))


def spectrum(x):
    return np.abs(sig.stft(x, RATE, nperseg=960, noverlap=480, boundary=None)[2][1:321])


def analyze(frame, bitrate, source):
    result = subprocess.run(
        [ROOT / "codec.exe", str(frame), str(bitrate)], input=source.astype("<f4").tobytes(),
        capture_output=True, check=True
    )
    lag, count, length, peak, enc, dec = map(int, result.stderr.split())
    decoded = np.frombuffer(result.stdout, "<f4").astype("float64")
    assert decoded.size == source.size and np.isfinite(decoded).all()
    observed = sig.correlate(decoded, source, mode="full").argmax() - (len(source) - 1)
    assert lag > 0 and abs(observed - lag) <= 2
    ref, audio = source[:-lag], decoded[lag:]
    a, b = spectrum(ref), spectrum(audio)
    active = a > a.max() * .00316
    return [frame / 48, bitrate / 1000, round(length * 8 * 48 / (count * frame), 1),
            count, peak, lag / 48, round(db(power(audio) / power(ref)), 3),
            round(db(power(ref) / power(ref - audio)), 2),
            round(float(np.mean(abs(db(a[active]) - db(b[active])))), 3),
            round(enc / count, 2), round(dec / count, 2)]


def main():
    rate, pcm = wav.read(ROOT / "synthetic.wav")
    assert pcm.ndim == 1 and np.any(pcm != 0)
    ref = sig.resample_poly(pcm.astype("float64"), RATE, rate)
    ref /= 2.0 * abs(ref).max()
    ref = np.pad(ref, (0, (-len(ref)) % 960))
    with (ROOT / "codec-matrix.csv").open("w", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(("packet_ms requested_kbps opus_kbps count peak_bytes lookahead_ms "
                         "level_delta_db snr_db active_bin_error_db enc_us dec_us").split())
        for frame in (480, 240, 120, 960):
            for bitrate in (0, 48000, 64000, 80000, 96000, 128000):
                row = analyze(frame, bitrate, ref)
                writer.writerow(row)
                print(row[:9], flush=True)


if __name__ == "__main__":
    main()
