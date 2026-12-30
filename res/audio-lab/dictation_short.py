"""Unconstrained offline dictation of twelve additional synthetic Taiwanese Mandarin sentences."""
import argparse
import csv
from io import BytesIO
from pathlib import Path
import subprocess

from dictation import edits, encode, match_level, recognize, tokens
import numpy as np
from scipy.io import wavfile
from scipy.signal import resample_poly


TEXT = (
    "今天早上的會議改到十點，請先把討論的資料整理好。",
    "遠端畫面已經連上，麻煩看一下右上角的音量設定。",
    "如果現在聽得見我的聲音，請在對話視窗回答一聲。",
    "這支麥克風只傳送人聲，另一支放在會議室的桌上。",
    "下午可能會下大雨，離開辦公室以前記得帶一把傘。",
    "重新開機之後，原本的檔案和設定應該都還在。",
    "我先分享桌面，再把正在播放的簡報聲音加進來。",
    "請把耳機拿下來，看看喇叭有沒有發出奇怪的回音。",
    "這份報告的最後一頁有兩張圖，分別顯示速度和音量。",
    "網路不穩的時候，剛開始說話的幾個字有時聽不清楚。",
    "星期五晚上要搭火車去台中，車票已經放在書包裡。",
    "等我把第二個視窗關掉，我們就可以繼續測試了。",
)
CASES = ((0, 0, "pcm"), (10, 0, "complete"), (10, 96, "complete"), (5, 96, "complete"),
         (5, 96, "zero"), (5, 96, "plc"), (0, 0, "repeat"))
FIELDS = ("sentence", "speed", "peak_dbfs", "packet_ms", "kbps", "policy", "reference_units",
          "recognized_units", "edits", "edits_vs_pcm", "first_matches", "last_matches")

# Read the text as data. The PowerShell command is fixed, including voice locale.
# Only call Speak after routing the synthesizer into a memory buffer.
SYNTHESIZE = r"""
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
$source = New-Object System.IO.MemoryStream
[Console]::OpenStandardInput().CopyTo($source)
$phrase = [Text.Encoding]::UTF8.GetString($source.ToArray())
$speech = New-Object System.Speech.Synthesis.SpeechSynthesizer
$wav = New-Object System.IO.MemoryStream
try {
    $choice = $speech.GetInstalledVoices() | Where-Object {
        $_.Enabled -and $_.VoiceInfo.Culture.Name -eq 'zh-TW'
    } | Select-Object -First 1
    if (!$choice) { throw 'Missing zh-TW voice' }
    $speech.SelectVoice($choice.VoiceInfo.Name)
    $speech.Rate = [int]$env:FIELD_SYNTH_SPEED
    $speech.SetOutputToWaveStream($wav)
    $speech.Speak($phrase)
    $speech.SetOutputToNull()
    $bytes = $wav.ToArray()
    [Console]::OpenStandardOutput().Write($bytes,0,$bytes.Length)
} finally {
    $speech.Dispose()
    $wav.Dispose()
    $source.Dispose()
}
"""


def synthesize(text, speed):
    import os
    cmd = ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", SYNTHESIZE]
    data = subprocess.run(cmd, input=text.encode("utf8"), capture_output=True, check=True,
                          timeout=60, env={**os.environ, "FIELD_SYNTH_SPEED": str(speed)})
    rate, samples = wavfile.read(BytesIO(data.stdout))
    if not (samples.ndim == 1 and rate <= len(samples) < 15 * rate and np.any(samples)):
        raise ValueError("Unexpected synthesizer result")
    signal = resample_poly(samples.astype("float64"), 48000, rate)
    return np.pad(signal / np.max(np.abs(signal)), (0, -len(signal) % 480))


def score(expected, words, clean):
    first = bool(words) and words[0] == expected[0]
    last = bool(words) and words[-1] == expected[-1]
    return (len(expected), len(words), edits(expected, words), edits(clean, words), int(first), int(last))


def trial(folder, helper, paired=False):
    rows = []
    calibrated = []
    for idx, text in enumerate(TEXT, 1):
        expected = tokens(text, "zh-TW")
        for speed in (0, 4):
            source = synthesize(text, speed)
            for dbfs in (-12, -36):
                original = source * (10 ** (dbfs / 20))
                for step, rate, policy in CASES:
                    pcm = original[:-120] if not step else encode(folder, original, step, rate, policy)[1]
                    words = recognize(helper, "zh-TW", pcm)
                    if policy == "pcm":
                        clean = words
                    options = (idx, speed, dbfs, step, rate, policy)
                    rows.append((*options, *score(expected, words, clean)))
                    if paired:
                        adjusted = recognize(helper, "zh-TW", match_level(pcm, dbfs, -12))
                        if policy == "pcm":
                            adjusted_base = adjusted
                        calibrated.append((*options, *score(expected, adjusted, adjusted_base)))
        print("Synthetic phrases checked", idx, len(rows), flush=True)
    return rows, calibrated


def write(path, rows):
    with path.open("x", encoding="ascii", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(FIELDS)
        writer.writerows(rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("codec_folder", type=Path)
    parser.add_argument("dictation_exe", type=Path)
    parser.add_argument("report", type=Path)
    parser.add_argument("--matched-report", type=Path, help="Also level-match each received test offline")
    args = parser.parse_args()
    reports = [args.report] + ([args.matched_report] if args.matched_report else [])
    if any(f.exists() or f.suffix.lower() != ".csv" for f in reports) or len(
            {f.resolve() for f in reports}) != len(reports):
        parser.error("Specify distinct new CSV outputs")
    records, calibrated = trial(args.codec_folder.resolve(), args.dictation_exe.resolve(),
                                args.matched_report is not None)
    write(args.report, records)
    if args.matched_report:
        write(args.matched_report, calibrated)
