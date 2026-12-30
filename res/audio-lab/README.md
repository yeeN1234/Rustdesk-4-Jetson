# RustDesk Nexus · 音訊實驗與回歸測試

基於 [RustDesk](https://github.com/rustdesk/rustdesk) 的非官方社群分支。

[摘要與限制](../../docs/audio-transport.zh-TW.md) · [Windows 操作](../../docs/windows-microphone-redirection.zh-TW.md) · [驅動測試](../windows-audio-driver/README.zh-TW.md)

從專案根目錄執行。所有方法都使用合成訊號。虛擬線測試需要測試者自行確認兩端閒置、未設為任何一種播放或錄音預設，沒有會議或轉錄程式監聽。自有驅動與 VB-CABLE 是分開的測試對象。不要在共享連線上廣播測試音。

## 使用雙機量測頁

用瀏覽器直接開啟[雙機音訊量測](paired-clock.html)。不需安裝或啟動伺服器，測試音由頁面產生，延遲錄音由測試者使用共用時鐘的設備另行取得。詳見[雙機接線與條件](../../docs/audio-transport.zh-TW.md#下一輪雙機實測)。勿把範例錄音和其他來源混在一列結果中。若從驗證資料的 ZIP 單獨重跑測試，先將主包的 `paired-clock.html` 複製到這個目錄。

```powershell
node --test res/audio-lab/test_paired_clock.cjs
# 若已用後面的 codec.ps1 建好專案的 codec.exe，可一併驗證實際編解碼。
$env:FIELD_CODEC = '1'
try { node --test res/audio-lab/test_paired_clock.cjs } finally { Remove-Item Env:FIELD_CODEC }
```

測試不開音效裝置。除了人工注入缺段、回音、負延遲、反相、增益變化及可重現的噪聲，也驗證 44.1／48／96 kHz、16／24／32 位元 PCM、32 位元浮點和延伸 WAV。基本測試共七項，加入實際 Opus 後共九項。延遲測試接受單個 1 至 90 秒、64 MiB 以內的雙聲道 WAV。自動偵測以共同前半段定位，再由後半段辨認各短音，最後於 48 kHz 的訊號上細調時間。無法可靠區分的短音不會補成 0 ms。

**音量獨立檢查**　[接收端音量檢查](paired-clock.html#level) 只要 B 錄下同一組 24 段測試音。單聲道直接用，立體聲只用左軌。另支援 16、22.05、24、32 kHz，依序檢查音量、缺少、重複及首尾變化，匯出 CSV 不會包含延遲或檔名。相對增益以接收到的測試音與本頁產生的數位訊號比較，並非聲壓計讀值。前六段及最後六段各須有四段以上可用，才顯示首尾差。不足門檻時以橫線表示。未檢出不必然是丟包。用真實 Opus 及半振幅合成資料驗證，並以單軌 WAV 注入一段缺失和結尾減半，頁面正確判別 23／24 及 −6.02 dB。

## 離線比較

1. `route_bench.rs` 直接載入 `libs/base/src/mic_audio.rs`，不需要 Cargo、音訊裝置或外部網路。對每種網路輸入重播 12 個種子及回呼相位。每次 60 秒，8 種情境與 5 種封包／播放組合共 480 組。基準與新版共用相同延遲軌跡。內含假設的 8 ms 單向網路時間、取樣／裝置排程相位及 2.5 ms 編碼前視，沒有 Windows 虛擬線或會議軟體。
2. `codec.ps1` 使用 Windows 本機 System.Speech 優先合成中文，沒有中文語音時改用內建英文測句。以產品相同的 magnum-opus 執行 4 種封包時間和 6 種位元率。需有完成的 Windows Release 原生依賴、Python 3.10 以上、NumPy 與 SciPy。合成參考 WAV 只放在本機建置目錄。波形比對使用互相關對齊，頻譜採 20 ms 視窗，活躍頻格門檻相對最大幅度約 −50 dB。SNR 不能代替盲聽或辨識正確率。
3. `report.py` 只解析數值，不複製測試日誌。延遲表中的 P50 和 P95 為每輪各自計算。網路摘要為 12 次分位數的平均，峰值為跨次最大值。程式會拒絕缺少資料或測試失敗的紀錄。

```powershell
New-Item -ItemType Directory -Force -Path target/audio-lab | Out-Null
rustc --edition=2021 -O --test libs/base/src/mic_audio.rs -o target/audio-lab/dsp.exe
& target/audio-lab/dsp.exe
rustc --edition=2021 -O res/audio-lab/route_bench.rs -o target/audio-lab/bench.exe
& target/audio-lab/bench.exe --sweep | Set-Content -Encoding ascii target/audio-lab/route.csv
python -B res/audio-lab/report.py --out target/audio-lab/metrics --sweep target/audio-lab/route.csv
powershell.exe -NoProfile -File res/audio-lab/codec.ps1 -TargetDir $env:CARGO_TARGET_DIR -Vcpkg $env:VCPKG_ROOT
```

## 合成語音可懂度

若有繁體中文（台灣）及美式英語的 Windows 本機 System.Speech 語音，可加跑 96 組比較。以一般和較快語速、−6／−24／−42 dBFS 峰值各做一輪。4 組完整編碼另配 4 組缺包處理。每 500 ms 抽掉 10 ms，按相同的時間位置比較寫零和解碼器補償。這是受控的缺口，不能直接換算為網路封包遺失率。

`speech.py` 只從已核對 SHA-256 的 [pystoi 0.4.1 純 Python wheel](https://pypi.org/project/pystoi/0.4.1/) 載入，不需全域安裝。先安裝 NumPy 和 SciPy。量測輸出為 `target/audio-lab/codec/speech.csv`。這一步不使用語音辨識，也不上傳音檔。

```powershell
python -m pip download --only-binary=:all: --no-deps --dest target/audio-lab/analysis pystoi==0.4.1
$wheel = 'target/audio-lab/analysis/pystoi-0.4.1-py2.py3-none-any.whl'
powershell.exe -NoProfile -File res/audio-lab/codec.ps1 -TargetDir $env:CARGO_TARGET_DIR -Vcpkg $env:VCPKG_ROOT -IntelligibilityWheel $wheel
```

## 本機離線聽寫比較

承接上面產生的四份合成測句及 `codec.exe`。使用 Windows 本機的 .NET Framework 4.8 和已安裝的繁中、英文語音辨識器。確認此目錄只含本次產生的合成音檔。測試不讀麥克風、不需要網路。每個條件都重新啟動辨識程序、關閉自我調適並核對該設定，使用一般聽寫文法，沒有把答案交給辨識器。[Microsoft 音訊串流輸入](https://learn.microsoft.com/en-us/dotnet/api/system.speech.recognition.speechrecognitionengine.setinputtoaudiostream?view=netframework-4.8)

```powershell
$net = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$src = Join-Path $PWD 'res\audio-lab\Dictation.cs'
$exe = Join-Path $PWD 'target\audio-lab\dictation-test.exe'
$result = 'target/audio-lab/codec/dictation.csv'
if ((Test-Path -LiteralPath $exe) -or (Test-Path -LiteralPath $result)) { throw 'Choose new output names' }
& "$net\csc.exe" /nologo /optimize+ /platform:x64 "/reference:$net\WPF\System.Speech.dll" "/out:$exe" $src
if ($LASTEXITCODE) { throw 'Build failed' }
python -B res/audio-lab/test_dictation.py
if ($LASTEXITCODE) { throw 'Scoring checks failed' }
python -B res/audio-lab/dictation.py target/audio-lab/codec $exe $result
```

1. 每種語言一段短文，以兩個語速和三個音量測試。每組先送原始 PCM，測完八個 Opus 條件後重送同一份 PCM 量測辨識器自己的差異。每組 10 次，共 120 次。原音和解碼波形扣除同樣長度的尾端或前視，降至 16 kHz 單聲道 16 位元，在頭尾分別補 300、800 毫秒靜音，不對個別路徑重新正規化音量。
2. 辨識內容僅經程序管線傳回計分。兩種語言先做 Unicode NFKC 並忽略大小寫及標點。中文逐個文字和數字計算，零至九對應單一數字。英文按字母串和每個數字分詞，0 至 9 對應英文單字。缺字、多字和替換各計一次，除以原測句長度得錯誤率。若沒有辨識出任何內容，以整句遺漏計算。
3. `edits` 對照已知句子，`edits_vs_pcm` 對照同語速音量首次未編碼的辨識結果。只有第二者為零也可能兩次都認錯。CSV 不含辨識文字、裝置名稱、檔案路徑或聲音。辨識器、音色和語言套件差異都可能改變結果。此測試不經遠端網路，不測量 Codex 或其他雲端語音服務。

可再執行 `python -B res/audio-lab/dictation.py target/audio-lab/codec $exe target/audio-lab/codec/dictation-match.csv --level-match`。這一組把原音或解碼樣本先四捨五入到 16 位元，再按合成時的已知峰值在記憶體內補足到 −6 dBFS 的名義輸入。先驗證不削波，再依相同方式送到辨識器。峰值欄記錄的是**校正前**的合成訊號。共 60 次，包含 PCM、10 ms 自動、10 ms 96 kb/s、5 ms 96 kb/s 和 PCM 複測。校正不經喇叭，沒有改系統音量或啟用產品的自動增益。

另以 `python -B res/audio-lab/dictation_short.py target/audio-lab/codec $exe target/audio-lab/codec/dictation-short.csv --matched-report target/audio-lab/codec/dictation-short-matched.csv` 重建 12 句繁中短句的比較。每個條件使用同一份資料分別直接計分、量化後依已知振幅校正至名義峰值 −12 dBFS 再計分。每組各 336 次。每句兩種語速、峰值 −12 及 −36 dBFS，分別送原音、10 ms 自動、10 ms 96 kb/s、5 ms 96 kb/s、5 ms 缺口填零、5 ms 缺口補償、原音複測。每次只把固定文字交給本機語音合成器，以記憶體串流接回波形。每個欄位的字數採相同規則，`first_matches` 和 `last_matches` 分別表示首字或尾字是否完全相同。這兩項也受同音字、辨識器斷句和用字影響，無法單獨用於判定音訊遺失。

## Windows 原生測試

在具有本專案相依套件、相符的 Flutter bridge、原生 DLL 和可用測試設定目錄的 Windows x64 環境執行。使用本機加密回環，沒有建立公開註冊。為避免選到實體麥克風，僅執行下列具名測試。實體輸入測試有獨立的環境變數和同意要求，這裡不啟用。

```powershell
$opts = @('--locked', '--release', '--target', 'x86_64-pc-windows-msvc', '--features', 'hwcodec,vram,flutter', '--lib')
$env:RUSTDESK_TEST_LIVE_MIC = $null
cargo test @opts -- microphone audio_resampler client::audio_playback server::audio_service server::connection::test::session_scope_ server::connection::test::login_scope_latches_session_scope --test-threads=1
cargo test @opts -- microphone::audio::tests::vb_cable_ microphone::audio::tests::windows_microphone_picker_metadata --ignored --nocapture --test-threads=1
$env:RUSTDESK_TEST_AUDIO_APP = '1'
cargo test @opts -- microphone::audio::probe::selected_application --ignored --exact --nocapture --test-threads=1
$env:RUSTDESK_TEST_AUDIO_APP = $null
```

指定程式測試只接受自行建立的子程序。它在預設輸出播放低於 16 位元最小量化階的測試訊號，經本機程式清單、選擇鍵、WASAPI 和 50% 音量進入混音器。另可在 Visual Studio 的 x64 Native Tools 命令列驗證兩個程序互相隔離、過期選擇、拒絕自身及程式退出。

```bat
cl /nologo /std:c++17 /W4 /WX /O2 /MT /EHsc /DUNICODE /D_UNICODE res\audio-lab\windows_process_test.cpp /Fo:target\audio-lab\process-test.obj /Fe:target\audio-lab\process-test.exe /link ole32.lib uuid.lib
target\audio-lab\process-test.exe
```

## 量測 VB-CABLE 的延遲與音量

需要 48 kHz、浮點共用格式且可用 5 ms 播放週期的 VB-CABLE。測試透過兩個本機加密端點傳送音訊封包。計時起點是合成訊號準備編碼，終點是包含匹配訊號開頭的第一個 10 ms 擷取區塊到達。接收端會以互相關找出測試訊號，個別讀值受回呼分塊和作業系統排程影響。

- `Previous` 重現舊版 Opus 自動位元率與 10 ms CPAL 播放佇列。沒有執行舊版整個 RustDesk。
- `Compatible` 使用新的編碼器及接收邏輯，仍為 10 ms 封包和一般 CPAL 輸出。
- `Mixed` 以 10 ms 封包進入 5 ms WASAPI 播放週期。此組另測四種音量和 50% 第二音源。單麥收音端不支援 5 ms 但目標端支援時，也可以收到 10 ms 封包。
- `Fast` 使用 5 ms 封包和 5 ms WASAPI 播放週期。測試會拒絕把相容模式算成快速模式。

每輪延遲測試採正序再反序，各模式兩次各 24 個訊號。穩定度測試每模式另跑 120 秒，以 20 ms 視窗測 950 Hz 主音和 1550 Hz 第二音源。主音 −30 dBFS 峰值，第二音源以相同振幅乘上 0.5。每 10 秒記錄增益中位數與低端第 5 百分位數。任一頻格下降超過 3 dB 計一次頻格異常。總能量比預期低 3 dB 以上及能量正常但基頻偏移超過 5 Hz 分別列計。裝置占用檢查由獨立執行緒執行。

```powershell
$env:RUSTDESK_TEST_VIRTUAL_MIC = '1'
$env:RUSTDESK_TEST_AUDIO_LONG = $null
$latency = @()
foreach ($n in 1..5) {
    $path = "target/audio-lab/timing-$n.log"
    cargo test @opts -- microphone::audio::probe::virtual_latency --exact --ignored --nocapture --test-threads=1 *> $path
    if ($LASTEXITCODE) { throw 'Latency probe failed' }
    $latency += $path
}
$steady = @()
foreach ($mode in 'Previous', 'Compatible', 'Mixed', 'Fast') {
    $env:RUSTDESK_TEST_AUDIO_MODE = $mode
    $path = "target/audio-lab/steady-$mode.log"
    cargo test @opts -- microphone::audio::probe::sustained_mix --exact --ignored --nocapture --test-threads=1 *> $path
    if ($LASTEXITCODE) { throw 'Steady-state probe failed' }
    $steady += $path
}
cargo test @opts -- microphone::audio::probe::stall_and_revoke --exact --ignored --nocapture --test-threads=1
if ($LASTEXITCODE) { throw 'Recovery or permission check failed' }
$env:RUSTDESK_TEST_VIRTUAL_MIC = $null
$env:RUSTDESK_TEST_AUDIO_MODE = $null
python -B res/audio-lab/report.py --out target/audio-lab/metrics --probes @latency --steady @steady
```

長時間測試另開一輪，先將 `$env:RUSTDESK_TEST_AUDIO_LONG = '1'` 且使用獨立輸出目錄。只跑 `sustained_mix`，逐一指定 `Previous`、`Compatible`、`Mixed`、`Fast`，每種 30 分鐘。測完清除變數。記憶體內分析較長的合成訊號需要約 1 GB 可用 RAM，不會寫入錄音。長測期間如需使用該虛擬線，請先結束測試。

`report.py --steady` 輸出兩份檔案。`steady.csv` 保留每個 10 秒區段的中位數、低分位數與各類觀測次數。`steady-extremes.csv` 只列有異常的區段，以 `mode`、`trial` 和 `end_s` 連回同輪的摘要。`end_s=860` 代表第 850 至 860 秒，主音、第二音源、總能量的最小值與最大絕對頻偏分別統計，未必屬於同一個 20 毫秒視窗。全程穩定時第二份只有欄名。30 分鐘紀錄若缺漏或重複任一異常區段，匯出會失敗。兩份都不包含來源路徑或音訊。

`stall_and_revoke` 替換操控端的實體資料源，保留控制訊息、加密回環、接收工作執行緒及實際虛擬線。刻意延遲交付 15、30、65 ms，跳過一包及連續兩包，重複發送同序號，最後在接收端撤權。撤權後送過期資料，確認不能自行重新開始。測試輸出尾音為從撤權到最後一個達到 −80 dBFS 門檻之擷取區塊的毫秒數，包含虛擬裝置的排隊時間。這不量測兩台實體機器之間通知延遲。

### 受控延遲和堵塞

`network::gated_delivery` 以另一條測試執行緒定時編碼及寫入加密 TCP。接收端依時間表等候後才從同一條本機 TCP 讀出封包，保留先後順序。另有一條測試專用的時間戳記佇列，不會經過它傳送聲音。播放端、讀回端和背景裝置檢查仍各自運作。這能比較受控的讀取延誤，不能代表實際基地台、封包重傳、影片解碼或 WAN 頻寬。

每輪各測四種路徑和三種條件，系統負載可能影響讀取時間。每組送出 24 個長 10 ms 的合成訊號，起始相隔 330 ms。以 300 ms 內互相關峰值達到參考能量的 0.3 作為收到。未達門檻記為未檢出，可能是缺失、失真或時間超過量測範圍。音訊封包另逐一核對。每組重建本機通道，交換測試順序，僅在閒置、非預設的 VB-CABLE 上執行。

| 條件 | 讀取排程 |
|---|---|
| Fixed | 準備編碼後最早 8 ms 讀取。 |
| Jitter | 最早 8 至 21 ms 讀取。每 10 ms 一筆可重播的擾動，兩種封包週期使用同一份時序。 |
| Blocked | 以 8 ms 為基準，在第 2、6、10、14、18、22 個訊號開始前 10 ms 的封包多等 65 ms。後面的封包必須依序讀取。 |

```powershell
$env:RUSTDESK_TEST_VIRTUAL_MIC = '1'
$files = @()
try {
    foreach ($round in 1..6) {
        $env:RUSTDESK_TEST_LINK_ROUND = "$round"
        $out = "target/audio-lab/link-$round.log"
        if (Test-Path -LiteralPath $out) { throw 'Choose new log files' }
        cargo test @opts -- microphone::audio::probe::network::gated_delivery --exact --ignored --nocapture --test-threads=1 *> $out
        if ($LASTEXITCODE) { throw 'Gated probe failed' }
        $files += $out
    }
} finally {
    $env:RUSTDESK_TEST_VIRTUAL_MIC = $null
    $env:RUSTDESK_TEST_LINK_ROUND = $null
}
python -B res/audio-lab/report.py --out target/audio-lab/network-results --network @files
python -B res/audio-lab/test_report.py
```

`network.csv` 的 `ingress_us` 從準備編碼算到該訊號第一包在接收端解開訊息，`delay_us` 到 VB-CABLE 收到訊號所在區塊。兩者起點相同，勿相加。未檢出的延遲與增益標成 NA。報表的分位數以所有檢出訊號排序，取大於等於分位位置的第一個樣本。另列出刻意堵塞的 6 個和其餘 18 個，避免把檢出率較低誤解成延遲較低。偵測到其他程式開始讀寫虛擬線或裝置變成預設，測試會中止。

## Windows 與 Linux 音訊封包

從各自已能建置本專案的工作目錄執行，兩邊都使用已有的相依套件和既有橋接產物。Linux 的庫和封裝測試映像準備方式見[發行驗收](../release/README.md)。在乾淨的建置目錄執行，或使用各自的 `CARGO_TARGET_DIR`。以下示範使用預設目錄。

```powershell
cargo build --release --locked --offline --target x86_64-pc-windows-msvc --features hwcodec,vram,flutter --example mic_loopback
$win = "target/x86_64-pc-windows-msvc/release/examples/mic_loopback.exe"
& $win single
& $win mix
```

```sh
cargo build --release --locked --offline --features flutter,unix-file-copy-paste,linux-pkg-config --example mic_loopback
probe=$(realpath target/release/examples/mic_loopback)
"$probe" single
"$probe" mix
```

`examples/mic_loopback.rs` 只產生 8 秒的合成資料。預設使用 127.0.0.1 上的臨時 TCP 及 RustDesk 的加密傳輸、訊息、Opus、混音與播放演算法。檢查 `OPEN → READY → AUDIO → CLOSE`、每包序號、長度、總位元組和解碼後三個頻率的振幅。單麥為 950 Hz、每包 5 ms，混音為 1550 Hz 加上等幅的 2350 Hz 乘 50%、每包 10 ms。測試用一次性隨機資料初始化兩端，沒有帳號、桌面登入、公開服務、裝置或網路穿透測試。資料按處理速度送出，不量測即時延遲。

`wire_compat.py` 讓兩個原生測試程式改經匿名管線雙向互通，各方向測兩種格式。兩個可執行檔都在同一作業系統時直接傳入兩條路徑。Windows 對 WSL 的範例中，Linux 路徑指向 WSL 檔案系統內的測試程式，Docker 須位於該發行版。請使用自己的測試映像，調整範例路徑。CSV 輸出目錄須已存在，同名檔案不覆寫。

```powershell
$probe = '/work/target/release/examples/mic_loopback'
foreach ($ver in '22.04', '24.04') {
    $img = "rustdesk-local:portal-$ver"
    python -B res/audio-lab/wire_compat.py $win $probe --wsl Ubuntu --image $img --label-a Windows --label-b "Ubuntu-$ver" --out "target/audio-lab/wire-$ver.csv"
    if ($LASTEXITCODE) { throw 'Wire probe failed' }
}
```

### 另測 Linux ARM64

在 WSL 準備一般 ARM64 版本的同一個範例、相符的 Linux ARM64 根檔案系統、x64 版 `qemu-aarch64` 和必要執行庫。下面三個絕對路徑指向 Docker 主機上的測試資料，容器內以唯讀掛載。這個環境只用於比對訊息、編解碼和混音結果，不能推論實體 Jetson 的硬體加速、聲音延遲或影格率。

```powershell
$armProbe = '/work/target/aarch64-unknown-linux-gnu/release/examples/mic_loopback'
$qemuDir = '/work/arm-qemu'
$sysroot = '/work/arm-sysroot'
python -B res/audio-lab/wire_compat.py $win $armProbe --wsl Ubuntu --image rustdesk-local:x64 --arm64 $qemuDir $sysroot --label-a Windows --label-b ARM64-QEMU --out 'target/audio-lab/wire-arm64.csv'
if ($LASTEXITCODE) { throw 'ARM64 wire probe failed' }
```

每組檢查單麥 1,600 包或混音 800 包。判讀混音結果時用 `level_2350 / level_1550` 計算第二路對主音的振幅比例，目標 50%。不同 CPU 的浮點結果允許小量差異，另檢查不屬於該路的音調是否混入。

## Linux PipeWire 預驗證

在具備 PipeWire、標準模組和命令列工具的 Linux 執行 `python3 res/audio-lab/pipewire_smoke.py`。程式建立私有 runtime、獨立服務及兩對虛擬節點，不連到桌面音訊伺服器。合成源和結果只使用記憶體檔案。測試確認一個錄音端只有 950 Hz，另一個錄音端只混合 1550 與 2350 Hz。這項測試只驗證 PipeWire 路由，沒有為 Linux 工作階段開啟麥克風直通。

有前述 Linux 程式時可另跑包含解碼資料的測試。它先在容器內執行回環，再把解碼聲音經匿名記憶體檔案送到私有服務。Ubuntu 22.04 的 pw-cat 讀寫記憶體 WAV，24.04 可用原始浮點串流。讀回至少 5 秒，以 40 ms 為單位核對振幅，未選頻格的振幅應低於 0.002。混音第二路與主音的振幅比應在 47% 至 53% 之間。不提供外部音訊檔案輸入。

```sh
set -eu
probe=$(realpath target/release/examples/mic_loopback)
for ver in 22.04 24.04; do
    docker run --rm --pull=never --network=none --read-only --cap-drop=ALL \
        --security-opt=no-new-privileges --user demo:demo --tmpfs /tmp:rw,nosuid,nodev,size=128m \
        -v "$PWD/res/audio-lab/pipewire_smoke.py:/pw.py:ro" -v "$probe:/mic_loopback:ro" \
        "rustdesk-local:portal-$ver" python3 -B /pw.py --wire-probe /mic_loopback
done
```

### Windows 送到 Ubuntu 的虛擬輸入

以下使用上文的 Windows `$win`、Linux `$probe` 和 Ubuntu 測試映像。在 WSL 的 Linux 檔案系統準備同版本的 `pipewire_smoke.py`。每個測試會在隔離的容器內同時讀取兩組虛擬麥克風。通常模式只解碼封包，附加 `--pipewire` 時固定由 A 傳到 B。

```powershell
$pw = '/work/res/audio-lab/pipewire_smoke.py'
foreach ($ver in '22.04','24.04') {
    $img = "rustdesk-local:portal-$ver"
    foreach ($n in 1..3) {
        $suffix = if ($n -eq 1) { '' } else { "-trial$n" }
        python -B res/audio-lab/wire_compat.py $win $probe --wsl Ubuntu --image $img --pipewire $pw --label-a Windows --label-b "Ubuntu-$ver" --out "target/audio-lab/pw-cross-$ver$suffix.csv"
        if ($LASTEXITCODE) { throw 'Virtual input readback failed' }
    }
}
```

每次先檢查 Windows 送出的合成封包、關閉訊息與解碼後的音量，再將解碼所得的浮點 PCM 交給繼承的匿名記憶體檔。標準輸入與輸出只傳 RustDesk 測試通道。測試不讀外部錄音，也不暴露主機 PipeWire 服務。另一條路由使用容器內的加密回環，另將振幅降至一半作為識別。單麥由 Windows 傳入時，預期單麥主頻的振幅為 0.12，混音為 0.06 與 0.03。改由 Windows 傳入混音時，預期單麥 0.06，混音 0.12 與 0.06。兩路的非選定頻格都要低於 0.002，混音比例維持在 47% 到 53%。

`mode` 指 Windows 送出的音源，`level_*` 是該音源在 B 端解碼後的振幅。`pw_mic_*` 與 `pw_mix_*` 分別是單麥與混音虛擬輸入的量測值。即使兩個來源的本機對照振幅不同，也應以各自的時間區段與固定頻率量測。這個測項尚未串入 Linux 桌面連線和工具列，也沒有量網路往返時間。

### 模擬 ARM64 解碼接到 x64 PipeWire

`--pipewire` 可配合 `--arm64`，讓同一個 Linux 測試程式在 QEMU 使用者模式接收合成封包並將結果送入 x64 私有音訊服務。這會驗證 ARM64 解碼與播放緩衝。它沒有執行 ARM64 的 PipeWire，無法用來判斷 Jetson 麥克風延遲。請先確認模擬器與 x64 映像的 GLIBC 版本相容。本輪的 QEMU 8.2.2 需 GLIBC 2.38，使用 Ubuntu 24.04 的測試映像。

```powershell
$img = 'rustdesk-local:portal-24.04'
foreach ($n in 1..3) {
    $suffix = if ($n -eq 1) { '' } else { "-trial$n" }
    python -B res/audio-lab/wire_compat.py $win $armProbe --wsl Ubuntu --image $img --arm64 $qemuDir $sysroot --pipewire $pw --label-a Windows --label-b ARM64-QEMU --out "target/audio-lab/pw-cross-arm64$suffix.csv"
    if ($LASTEXITCODE) { throw 'ARM64 decoder readback failed' }
}
```
