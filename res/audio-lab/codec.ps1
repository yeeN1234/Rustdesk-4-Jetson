# Use the same magnum-opus build as the RustDesk Windows x64 release.
# No device is opened. The reference is generated locally with System.Speech.
param(
  [string]$TargetDir = $env:CARGO_TARGET_DIR,
  [string]$Vcpkg = $env:VCPKG_ROOT,
  [string]$IntelligibilityWheel
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path "$PSScriptRoot/../..").Path
if (!$TargetDir) { $TargetDir = Join-Path $repo 'target' }
if (!$Vcpkg) { throw 'Pass -Vcpkg or set VCPKG_ROOT.' }
$deps = (Resolve-Path "$TargetDir/x86_64-pc-windows-msvc/release/deps").Path
$hostDeps = (Resolve-Path "$TargetDir/release/deps").Path
$native = (Resolve-Path "$Vcpkg/installed/x64-windows-static/lib").Path
$lib = Get-ChildItem -Path "$deps/libmagnum_opus-*.rlib" |
       Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (!$lib) { throw 'Build the x64 Windows release first.' }
$work = Join-Path $repo 'target/audio-lab/codec'
New-Item -Type Directory -Path $work -Force | Out-Null
rustc --edition=2021 --target x86_64-pc-windows-msvc -Ctarget-feature=+crt-static -Copt-level=2 `
  -L "dependency=$deps" -L "dependency=$hostDeps" -L "native=$native" `
  --extern "magnum_opus=$($lib.FullName)" "$PSScriptRoot/codec.rs" -o "$work/codec.exe"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Add-Type -AssemblyName System.Speech
$voice = New-Object System.Speech.Synthesis.SpeechSynthesizer
try {
    $local = $voice.GetInstalledVoices() | Where-Object {
        $_.Enabled -and $_.VoiceInfo.Culture.Name -like 'zh*'
    } | Select-Object -First 1
    if ($local) {
        $voice.SelectVoice($local.VoiceInfo.Name)
        $text = (Get-Content "$PSScriptRoot/phrase.zh-TW.txt" -Encoding UTF8 -Raw).Trim()
    } else {
        $text = 'Turn the microphone on. Can you hear the difference between six and seven? The first words and the quiet last syllables should stay clear. Testing one, four, seven, eight and five.'
    }
    $voice.SetOutputToWaveFile("$work/synthetic.wav")
    $voice.Speak($text)
    $voice.SetOutputToNull()
    if ($IntelligibilityWheel) {
        foreach ($language in @('zh-TW', 'en-US')) {
            $speaker = $voice.GetInstalledVoices() | Where-Object {
                $_.Enabled -and $_.VoiceInfo.Culture.Name -eq $language
            } | Select-Object -First 1
            if (!$speaker) { throw "Speech study requires an installed $language voice." }
            $voice.SelectVoice($speaker.VoiceInfo.Name)
            $phrase = if ($language -eq 'zh-TW') {
                (Get-Content "$PSScriptRoot/phrase.zh-TW.txt" -Encoding UTF8 -Raw).Trim()
            } else {
                (Get-Content "$PSScriptRoot/phrase.en-US.txt" -Encoding UTF8 -Raw).Trim()
            }
            foreach ($speed in @(0, 4)) {
                $voice.Rate = $speed
                $voice.SetOutputToWaveFile("$work/tts-$language-$speed.wav")
                $voice.Speak($phrase)
                $voice.SetOutputToNull()
            }
        }
    }
} finally { $voice.Dispose() }
python -B "$PSScriptRoot/codec.py" "$work"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
if ($IntelligibilityWheel) {
    python -B "$PSScriptRoot/speech.py" "$work" "$IntelligibilityWheel"
}
exit $LASTEXITCODE
