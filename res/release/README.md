# RustDesk Nexus · 本機發行驗收

RustDesk Nexus 是基於 RustDesk 的非官方社群分支。新下載檔使用 `rustdesk-nexus-` 前綴，保留原本的執行檔、服務、套件識別與設定路徑。

[平台結果與優先順序](../../docs/cross-platform-release.zh-TW.md) · [Ubuntu 預覽使用方式](UBUNTU.zh-TW.md) · [Windows 更新程式](../windows-mic-update/README.zh-TW.md)

以下指令從專案根目錄執行，腳本只應用於自己建立、可信任的本機產物。所有測試使用測試帳號與回環位址。請勿掛載主機的顯示伺服器、家庭目錄、PulseAudio、系統 D-Bus 或實體裝置。只有建置測試映像時需要套件來源。測試本身沒有對外網路。

## 實機記錄

用瀏覽器直接開啟 [跨平台實機驗收表](field-trials.html)，或在離線包的「版本規劃」找到同一份表。操控端和被控端分開，第一輪先測兩台 Windows 與 Jetson，第二輪測 Ubuntu，第三輪測兩種 Mac。環境或安裝檔缺少時選「受阻」。只有已經試過且不符合條件才選「未通過」。所有結果由測試人員填入，工具不會讀取裝置或主動建立連線。

一次記錄固定的一組版本和環境。每次關閉前按「匯出全部 CSV」取得 `rustdesk-nexus-trials.csv`，自行用不含識別資料的版次或輪次區分檔名。驗收表版本沿用 `Field-1`，可接續更名前的紀錄。在新開啟的空表按「接續上次記錄」，選取未經試算表修改的原始檔。不同版本、缺列、額外欄位及非預期結果會整份拒絕。請將獨立的延遲和 FPS 數據另外保留。

可用已有的 Playwright Python 及 Chromium 重跑畫面和 CSV 檢查。可選的 `--browser` 參數指定本機 Chromium 執行檔。測試使用臨時離線瀏覽器和合成選項，沒有連入其他設備。

```sh
python3 -B res/release/check_trials.py
```

## 自動檢查

使用 Python 3.10 以上。檢查 Jetson deb 另需 Debian 的 `dpkg-deb`。第一個命令檢查包括錯誤平台、過高的 GLIBC、非預期檔案、缺少用途說明等失敗案例。第二個命令不需要 Mac。檢查來源檔不能驗證執行時的 TCC 授權。

```sh
python3 -B -m unittest discover -s res/release -v
python3 -B res/release/mac_preflight.py
```

`verify_preview.py` 只檢查所指定的檔案，不執行更新、不解壓到系統或發布。報表僅包含檔名、格式、大小、SHA-256 及可驗證的版本屬性。Windows 的 EXE 與已審查的 ZIP 須同時提供。若要換版，先審查更新腳本內固定的雜湊值、成員清單和 Ubuntu 外掛集合。以下為本機預覽的路徑示例，請按實際建置位置調整。只核對桌面草稿時，可省略 Jetson 和兩個 macOS 選項。

```sh
lab=target/audio-lab
python3 -B res/release/verify_preview.py \
    --windows target/win-mic/updater/rustdesk-nexus-1.5.5-r12-windows-x64-audio-update.exe \
    --payload target/win-mic/flutter-work/RustDesk-1.5.5-win-x64-microphone.zip \
    --ubuntu-x64 "$lab/linux-final/rustdesk-nexus-1.5.5-ubuntu-x64-preview.2.tar.xz" \
    --jetson "$lab/jetson-preview/rustdesk-nexus-1.5.5-jetson.0.4.1.6-arm64.deb" \
    --mac-arm64 "$lab/mac-object-check/dsp-aarch64.o" \
    --mac-x64 "$lab/mac-object-check/dsp-x86_64.o"
```

還可指定 `--linux-x64` 和 `--linux-arm64` 的獨立核心。一般 ARM64 和 Jetson 可能有相同的 CPU 及 GLIBC 版本，額外以本分支使用的 Tegra 編碼管線標記區分。這是本地包裝檢查，無法單獨證明硬體功能、程式簽章、來源真實性或無害性。

### Android ARM64 的 Flutter 外掛檢查

在不含個人資訊的目錄建置。若成品帶有不宜公開的來源路徑，請改用乾淨目錄重新編譯。Flutter 可能透過 URI 查找 Dart 外掛註冊程式，直接改寫 `libapp.so` 的字串，即使長度與執行碼區段不變，也可能導致 `path_provider` 無法載入，讓 ID 伺服器設定失效。

上傳前，從同一次建置的 Gradle 輸出取得原始 `libapp.so`，與待發行 APK 比對。參考檔須獨立於待測 APK。以下指令從 Flutter 專案目錄執行。

```sh
python3 -B ../res/release/verify_preview.py \
  --android-arm64 build/app/outputs/flutter-apk/app-arm64-v8a-release.apk \
  --android-aot build/app/intermediates/stripped_native_libs/release/stripReleaseDebugSymbols/out/lib/arm64-v8a/libapp.so
```

另行核對 APK 簽章與套件版本。實機驗收須冷啟動，確認 App 顯示已儲存的測試伺服器並從首頁只輸入數字 ID。指定伺服器與公鑰的連線會略過預設設定，無法驗證此路徑。

### 檢查公開發行檔的建置路徑

在原本的 Windows 建置目錄執行下列命令。只檢查版本清單中校驗值完全一致的兩份桌面包。可以單獨指定 Ubuntu，或提供 Windows 更新檔和原始 ZIP 一組。若在其他位置檢查，可用 `--workspace` 指定編譯時的來源根目錄。

```powershell
python -B res/release/audit_paths.py `
    --windows target/win-mic/updater/rustdesk-nexus-1.5.5-r12-windows-x64-audio-update.exe `
    --payload target/win-mic/flutter-work/RustDesk-1.5.5-win-x64-microphone.zip `
    --ubuntu target/audio-lab/linux-final/rustdesk-nexus-1.5.5-ubuntu-x64-preview.2.tar.xz
```

- 只統計命中的檔案數，路徑不寫進輸出。結束碼 0 表示這些規則未命中，1 表示有待檢查的路徑，2 表示輸入不符合要求。這輪 Windows 有 3 個檔案帶工作區路徑，2 個檔案有 Windows 使用者目錄形態，因此整體預期回傳 1。Ubuntu 本輪 92 個檔案未命中。
- 規則涵蓋 UTF-8 和 UTF-16LE 的工作區字串、Windows 使用者路徑及常見 Linux 帳號目錄，只檢查解開一層後的內容。其他編碼、非典型帳號、巢狀壓縮、路徑變形及其他個人資料仍要另行審查。把路徑掃描和簽章檢查分開。
- 在 Visual Studio x64 Native Tools 的 PowerShell 環境可設定 `$env:FIELD_TEST_LINK_PATHS = '1'`，執行 `python -B res/release/test_audit_paths.py`，之後清除該環境變數。測試用 `rustc` 產生無標準函式庫的測試物件，直接交給 Microsoft 連結器產生沒有進入點的 DLL，全程不載入它。
- 這輪四組測試分別保留兩種路徑、只保留來源路徑、只保留符號路徑，以及兩者都不保留。Rust 的 `--remap-path-prefix` 處理原始碼路徑。Microsoft 連結器的 `/PDBALTPATH:%_PDB%` 讓 DLL 只記錄符號檔名。某些工具鏈已替連結器指定替代路徑，應以實際產物為準。Flutter、外掛及內嵌依賴要分開重建檢查。[Rust 編譯器說明](https://doc.rust-lang.org/rustc/remap-source-paths.html) · [Microsoft 連結器說明](https://learn.microsoft.com/en-us/cpp/build/reference/pdbaltpath-use-alternate-pdb-path)

### 產生這一版的發行草稿

在上方的 `verify_preview.py` 命令加上 `--notes "$lab/rustdesk-nexus-preview-r12.zh-TW.md"` 可另寫一份繁體中文 Markdown。這份草稿供離線預覽使用，與 `index.html`、`guide/` 及兩個測試檔放在同一層。正式發行前需改成已發布的文件與資產連結，再由維護者審查。腳本不建立 Git 標籤、不上傳檔案。

- 兩個供人試用的檔案必須同時符合已驗證的類型、檔名及 SHA-256。這一對預覽使用既有 Windows R12 內容及 Ubuntu 預覽 2 核心。Windows 更新程式外殼和 Ubuntu 內附說明已更名，程式畫面可能仍顯示 RustDesk。核心、測試用 deb、Mach-O 物件和驅動不會進入下載表。
- 更換建置時先重測，再審查 `PREVIEW_FILES` 白名單及草稿文字。即使來源相同，重新編譯 Windows 外殼也可能產生不同的校驗值。更名前的原檔仍可用於格式和路徑檢查，無法改檔名充作新版草稿。輸出必須是新檔案，避免蓋掉人工編輯的說明。預設不加 `--notes` 時仍可單獨檢查某個平台，不要求與本輪校驗值一致。
- 校驗值只確認檔案相同，不會推斷簽章、實機測試或上架資格。

### 核對與重包本機預覽

`pack_preview.py` 讀取已人工審查的離線目錄。請使用新的交付目錄，放入這一版的 `rustdesk-nexus-validation.zip`、`rustdesk-nexus-preview-r12.zh-TW.md`、兩個測試檔與校驗檔、頁面及完整校驗清單。先在同一份原始碼上校驗兩個建置、說明、頁面連結、驗證資料與 SHA-256，再選取指定的 17 個檔案，包含可單獨開啟的[雙機音訊量測頁](../audio-lab/paired-clock.html)。量測頁另比對原始碼，避免因重算校驗碼而混入不同工具。R10、R12 的半小時數據也要分別通過完整性檢查。每版四條路徑各有 180 個不重複的 10 秒摘要，總計各 90,000 個觀測區間。標記到異常的區段必須有對應極值，不能缺漏或重複。這是本輪已觀測的數量，不是其他音訊裝置的固定規格。使用 `--out` 時會把主校驗清單縮減為同包成員，避免列出舊版 EXE、未簽署驅動或開發 CAB。正常產物不得覆蓋。這項檢查適用於本版，不取代簽章、安全審查與逐項測試。放進檢查目錄的 HTML、數據與說明都應先經人工確認，勿使用來路不明的壓縮檔。

```sh
lab=target/audio-lab
python3 -B res/release/pack_preview.py "$lab/nexus-delivery"
python3 -B res/release/pack_preview.py "$lab/nexus-delivery" --out "$lab/rustdesk-nexus-preview-20261230.zip"
```

此命令不會重建應用程式，也不會從未過濾的日誌自動取材。驗證資料包內的程式和說明與本機原始碼做比對，僅容許 CRLF 與 LF 差異。若原始碼已有更新，要從對應快照重現本包，或重新整理實測證據及新一版的發行草稿。

## Jetson 實機紀錄的前後比較

`compare_jetson.py` 讀取來源測試整理的 `phase-seconds.csv`，保留固定偏移和自然起始兩種場景。只輸出場景、版本、輪次、來源秒、繪製數、Windows 首次辨識的畫面標記數。舊版的逐秒紀錄用於回歸比較，沒有重新連線或部署。

```sh
python3 -B res/release/compare_jetson.py target/jetson-perf/round415/phase-seconds.csv \
    --before 0.4.1.4 --after 0.4.1.5 --threshold 32 --seconds 12 \
    --out target/audio-lab/jetson-history.csv
```

以兩版相同場景、相同輪數及相同的來源秒長度為單位。每輪第一秒重置連續低速計數。輸入 CSV 必須有 `模式`、`階段`、`輪次`、`來源秒`、`繪製`、`實見`、`未見`、`實見≤32`、`實見≤38`。若同一筆重複、缺秒、兩組輪數不同，或兩個門檻的旗標不符，工具會拒絕產生比較結果。版本由執行者核對來源後填入。只想看摘要時省略 `--out`，現有輸出檔不會被覆寫。

## Ubuntu 桌面建置與封裝

這份配方從已準備好依賴的 Ubuntu 22.04 x86-64 建置環境開始，需安裝專案原有 Linux 建置依賴、clang、pkg-config、libvpx-dev、libyuv-dev、Flutter 3.24.5 與離線 Cargo、Pub 快取。本次使用和上游 1.5.5 相容的既有橋接產物與該版 Flutter 相容性修補，不在本地重新產生橋接。原始碼與打包一律使用 Linux 檔案系統和 LF。

以下只覆寫本次建置的 pkg-config 搜尋路徑，libvpx 的靜態版獨立放在該目錄，避免系統同時供應動態與靜態版本時誤連。libyuv 若已有合適的 .pc 就直接使用。

```sh
set -eu
pc=$(mktemp -d)
archdir=/usr/lib/x86_64-linux-gnu
cp "$archdir/libvpx.a" "$pc/"
sed "s|^libdir=.*|libdir=$pc|" "$archdir/pkgconfig/vpx.pc" > "$pc/vpx.pc"
if ! pkg-config --exists libyuv; then
    cat > "$pc/libyuv.pc" <<'PC'
prefix=/usr
libdir=${prefix}/lib/x86_64-linux-gnu
includedir=${prefix}/include
Name: libyuv
Description: Ubuntu libyuv-dev
Version: 0
Libs: -L${libdir} -lyuv
Cflags: -I${includedir}
PC
fi
export PKG_CONFIG_PATH="$pc${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
export VPX_STATIC=1
export LIBCLANG_PATH=/usr/lib/llvm-14/lib
flags=flutter,unix-file-copy-paste,linux-pkg-config
cargo build --offline --locked --release --lib --features "$flags"
lib=target/release/liblibrustdesk.so
if readelf -d "$lib" | grep 'libvpx.so'; then exit 1; fi
(
    cd flutter
    flutter --no-version-check --suppress-analytics pub get --offline --enforce-lockfile
    flutter --no-version-check --suppress-analytics build linux --release --no-pub
    flutter --no-version-check --suppress-analytics test --no-pub
)
bundle=flutter/build/linux/x64/release/bundle
cp "$lib" "$bundle/lib/librustdesk.so"
python3 -B res/release/package_ubuntu.py --bundle "$bundle" \
    --libvpx-copyright /usr/share/doc/libvpx-dev/copyright --out target/ubuntu-preview
```

封裝針對整個 Flutter 目錄，另附專案授權、libvpx 版權說明和 Ubuntu 指引。重複執行時若同名檔內容有異，腳本會拒絕覆蓋。這次的可重現性測試使用同一組已建置輸入，沒有宣稱不同機器從原始碼編出的程式碼會逐位元相同。請在新的空目錄檢查和解開自己建立的封裝，再對解壓後的目錄執行下列測試。

```sh
folder="rustdesk-nexus-$(tr -d '\r\n' < VERSION)-ubuntu-x64"
pkg="target/ubuntu-preview/$folder.tar.xz"
python3 -B res/release/verify_preview.py --ubuntu-x64 "$pkg"
testdir=$(mktemp -d)
tar --no-same-owner -xJf "$pkg" -C "$testdir"
bundle="$testdir/$folder"
```

## 兩個隔離桌面互連

需要支援 BuildKit 的 Linux Docker。兩個映像以 Ubuntu 的 runtime 套件建立。Xvfb + Openbox 只提供虛擬畫面，`seat.sh` 描述測試桌面的單一登入工作階段，不替換主機程式。所有測試容器都以非 root 使用者、唯讀檔案系統和私有暫存目錄執行。Wayland 操控測試把 Sway 巢狀執行於 Xvfb 以提供合成鍵鼠。RustDesk 本身只收到原生 Wayland 介面，沒有 DISPLAY，亦未啟用 Xwayland。

```sh
for ver in 22.04 24.04; do
    docker build --secret id=trust,src=/etc/ssl/certs/ca-certificates.crt \
        --build-arg RELEASE="$ver" -t "rustdesk-local:x11-$ver" res/release/x11
    docker build --build-arg TEST_DESKTOP="rustdesk-local:x11-$ver" \
        -t "rustdesk-local:portal-$ver" res/release/wayland
done
```

先以預設繪製重現靜止畫面，再切換至軟體繪圖。每個測試都是新建的臨時設定，不會改動真實桌面。若第一個命令出現 `No 1:1 test image`，請保留測試結果，接著獨立執行後面的比較。變更遠端畫面後能恢復時，仍應將靜止首幀列為失敗。

```sh
sh res/release/x11/run.sh "$bundle" rustdesk-local:x11-22.04 rustdesk-local:x11-24.04
```

```sh
set -eu
for ver in 22.04 24.04; do
    if [ "$ver" = 22.04 ]; then other=24.04; else other=22.04; fi
    sh res/release/wayland/run.sh "$bundle" "rustdesk-local:portal-$ver" startup
    TEST_RENDER=software sh res/release/x11/run.sh "$bundle" \
        "rustdesk-local:x11-$other" "rustdesk-local:x11-$ver"
    TEST_RENDER=software CONTROLLER=wayland sh res/release/x11/run.sh "$bundle" \
        "rustdesk-local:x11-$other" "rustdesk-local:portal-$ver"
done
```

### 測試 ScreenCast

在同一份乾淨的 release 建置目錄產生測試專用探針。連結的 scrap 必須來自本次建置。若發現多個版本，請選用隔離的建置目錄。執行檔名稱以 rustdesk 結尾並傳入 `--server` 以讓 scrap 走伺服器的 ScreenCast 分支。此探針不載入 RustDesk 服務。下列 ScreenCast 測試只在隔離的合成顯示器上測擷取，沒有系統輸入權限。

```sh
deps=target/release/deps
set -- "$deps"/libscrap-*.rlib
test "$#" = 1 && test -f "$1" || exit 1
rustc --edition 2021 -Copt-level=2 -Cpanic=abort -L "dependency=$deps" --extern "scrap=$1" \
    res/release/wayland/portal_capture.rs -o target/release/probe-rustdesk
sh res/release/wayland/run.sh "$bundle" rustdesk-local:portal-22.04 portal target/release/probe-rustdesk
```

測試選擇器在空白容器中先拒絕，再選唯一的 HEADLESS-1。確認 3 個畫面各 3 個取樣點的色彩，取樣後立即釋放，不保存圖片。使用 24.04 的預設映像執行這一項在本機無法取得有用的分享格式。不可將 22.04 的結果移植到 24.04。虛擬音訊獨立驗收見[音訊實驗](../audio-lab/README.md)。

### 測試 GNOME 分享畫面與遠端操作

Ubuntu 24.04 另用 Mutter 46.2 與 xdg-desktop-portal-gnome 46.2。Xvfb 提供巢狀顯示器，測試程式及 GTK 視窗都只用原生 Wayland。這個環境未執行完整的 GNOME Shell，也未掛載實體 GPU、鍵鼠或主機音訊。以下使用前面建好的 24.04 映像和同一個 `probe-rustdesk`。以 Release 核心編譯選項為準，若使用測試版 rlib，須確定 `-Cpanic` 與該庫一致。

```sh
docker build -f res/release/wayland/Dockerfile.mutter \
    --build-arg BASE=rustdesk-local:portal-24.04 -t rustdesk-local:mutter-24.04 res/release/wayland
sh res/release/wayland/gnome.sh rustdesk-local:mutter-24.04 target/release/probe-rustdesk
```

三組各自在空白容器執行，固定為 1366 × 768、100% 縮放、C.UTF-8。使用 GNOME 自帶的分享視窗，先拒絕、再選擇這塊虛擬螢幕。自動操作前核對視窗位置與開關像素，若後端介面不同應停止並調整測試，不會嘗試其他位置。測試只看色彩和事件，無截圖或錄影檔。

- `screen` 使用 ScreenCast。取消記住授權，分享測試螢幕後檢查三色各三點。
- `view` 使用 RemoteDesktop，維持互動關閉。顯示三色畫面後測試按鍵和按鈕，GTK 視窗應收到零次。
- `control` 只在獨立測試視窗選擇「Allow Remote Interaction」。透過 scrap 的 RemoteDesktop 介面，逐次核對 5 組絕對座標、滑鼠左鍵和字母 k。

三組最後都由用戶端呼叫 `Session.Close`，清空在途影格，再改變畫面兩次並檢查 1.2 秒內沒有取得新影格。用 RemoteDesktop 的兩組還會檢查已關閉的工作階段拒絕後續輸入。這與使用者在實機桌面列按下停止分享是不同的操作。[XDG Session](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Session.html) · [RemoteDesktop](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html)

### 完整應用程式連入 GNOME 測試桌面

這組改用已解開的可攜包。目標端在私有 Wayland 執行 RustDesk 前景程式，兩端共用沒有外網的回環介面。先處理軟體內核准，再透過 GNOME 的 RemoteDesktop 視窗允許測試桌面互動。GTK 測試畫面只有收到鍵鼠才改變顏色。操控端核對畫面，接收端另檢查座標、鍵值、按鍵數及斷線。下列測試只在暫存帳號關閉紋理繪製。

```sh
set -eu
host=rustdesk-local:mutter-24.04
for ver in 22.04 24.04; do
    TEST_PEER=gnome CONTROLLER=x11 sh res/release/x11/run.sh "$bundle" "$host" "rustdesk-local:x11-$ver"
    TEST_PEER=gnome CONTROLLER=wayland sh res/release/x11/run.sh "$bundle" "$host" "rustdesk-local:portal-$ver"
done
docker build -f res/release/wayland/Dockerfile.shell \
    --build-arg BASE="$host" -t rustdesk-local:shell-24.04 res/release/wayland
TEST_PEER=gnome CONTROLLER=gnome sh res/release/x11/run.sh "$bundle" "$host" rustdesk-local:shell-24.04
```

X11 操控端分別調整視窗為 1435 × 892、1434 × 891、1435 × 891、1434 × 892。目標螢幕固定 1366 × 768，以 1 比 1 顯示。每個尺寸測 5 個位置和按鍵。測試會列出每一批的最大偏差，超過 1 像素即失敗。Sway 與 GNOME Shell 各用一個 1 比 1 視窗，每場測 5 個位置及按鍵。GNOME Shell 操控端另有獨立的容器內 D-Bus，未連接主機服務。圖形程式不使用 Xwayland。

KWin 5.27.11 也可作為獨立的原生 Wayland 操控端。測試用另一個沒有外網的容器，不啟動完整 Plasma 桌面。只在拋棄式映像內建立無額外檔案權能的 KWin 副本，仍使用一般帳號和 `--cap-drop=ALL`。KWin 可能把主視窗擺在遠端視窗上方，先核對兩側的測試圖，再雙擊本機標題列使遠端視窗最大化。這個步驟在第一個遠端按鍵前已使用滑鼠，不能用來推斷 GNOME 的冷啟動首擊問題。

```sh
docker build -f res/release/wayland/Dockerfile.kwin \
    --build-arg BASE=rustdesk-local:portal-24.04 -t rustdesk-local:kde-24.04 res/release/wayland
TEST_PEER=gnome CONTROLLER=kwin TEST_FIRST_CLICK=cold \
    sh res/release/x11/run.sh "$bundle" rustdesk-local:mutter-24.04 rustdesk-local:kde-24.04
```

**保留的首擊失敗案例**　GNOME Shell 的一般流程在啟動測試程式前先於本機空白桌面按一下。下列命令將這一步取消。全新巢狀桌面未曾點擊時，本機重現第一下落到左上角，腳本依預期回傳非零值。不可把後面四次正確當作整組通過。重跑時應另記錄這一項，不影響其他平台的測試。

```sh
TEST_PEER=gnome CONTROLLER=gnome TEST_FIRST_CLICK=cold \
    sh res/release/x11/run.sh "$bundle" rustdesk-local:mutter-24.04 rustdesk-local:shell-24.04
```

### KWin 6 虛擬機的臨時授權與桌面連線

只在有 Linux x64、Docker BuildKit、有效的 HTTPS CA 憑證包及足夠記憶體的開發機上執行。建置從 Debian 13 取得 KWin、QEMU、PipeWire 及客體核心。執行使用 QEMU 軟體模擬，不需要主機的 KVM、DRM 或鍵鼠裝置。客體只讀映像本輪約 624 MiB，每次測試啟動一個全新客體。不要將主機的個人目錄、工作階段匯流排或顯示器掛進容器，也不要單獨在主機執行客體啟動腳本。

```sh
set -eu
fixture=res/release/wayland/kwin6
vm=rustdesk-local:kwin6-vm
docker build --secret id=trust,src=/etc/ssl/certs/ca-certificates.crt \
    -t "$vm" -f "$fixture/Dockerfile" res/release
# 先依上方 ScreenCast 一節編譯同一個測試探針。
probe=target/release/probe-rustdesk
sh "$fixture/run.sh" "$vm" "$probe"
sh "$fixture/run.sh" "$vm" "$probe" \
    target/ubuntu-preview/rustdesk-nexus-1.5.5-ubuntu-x64-preview.2.tar.xz
```

第一個測項先拒絕，再允許 KWin 的單次 RemoteDesktop 連線。檢查 3 種顏色各 3 個位置、5 個滑鼠與鍵盤事件、撤銷後按鍵遭拒，第一次變色後再等 4.5 秒。若收到影格會分類為關閉前畫面、兩次變色、黑色或其他，一律回報失敗。KWin 測試與 GNOME 共用的圖樣檢查已明確指定 GDK 3 與 GTK 3，避免測試機同時有 GDK 4 時載入錯誤版本。

第二個測項限定使用已核對 SHA-256 的 Ubuntu 預覽 2 壓縮檔。保留原始版本與只變更內附說明的 Nexus 版本兩組校驗值。先在拋棄式客體內拒絕一次測試請求，再啟動兩個測試帳號，透過回環連線，核准唯一的 RustDesk 及 KDE 單次請求。X11 操控端以軟體繪製顯示 KWin 6 的 1366 × 768 畫面，逐一驗證五組鍵鼠回饋、十次顏色變更和視窗關閉。每一組都要有點擊、按鍵按下及放開，順序不符或重複都會失敗。測試只數固定的合成按鍵，關窗後要同時確認測試連線消失、原本的監聽仍在。未出現可辨識的唯一核准要求會直接中止。KWin 測試使用 vgem、Mesa llvmpipe 和座席替身，不開啟公開註冊、不保留授權或原始日誌。完整測試需數分鐘，等待時間只用來判定測試是否逾時，不應當作網路或影像延遲。

## Mac 雙架構音訊物件

需要兩個已準備好的 Darwin Rust target 和 `llvm-lipo` 或 Apple 的 `lipo`。這項交叉檢查不連結 macOS SDK，不會產生可啟動的應用程式。若其中一個 target 在獨立 sysroot，僅為該目標的 rustc 加上 `--sysroot`。以下假設在同一環境建置和核對。也可在另一個已備妥 LLVM 的隔離環境只執行合併及拆分步驟。

```sh
set -eu
out=target/audio-lab/mac-object-check
mkdir -p "$out"
for cpu in aarch64 x86_64; do
    rustc --edition=2021 -O -Dwarnings --target "$cpu-apple-darwin" --crate-type=lib \
        --emit="metadata=$out/lib-$cpu.rmeta,obj=$out/dsp-$cpu.o" libs/base/src/mic_audio.rs
    rustc --edition=2021 -O -Dwarnings --target "$cpu-apple-darwin" --test --emit=obj \
        -o "$out/tests-$cpu.o" libs/base/src/mic_audio.rs
done
tool=${LIPO:-llvm-lipo-18}
for target in tests dsp; do
    f="$out/$target"
    "$tool" -create "$f-aarch64.o" "$f-x86_64.o" -output "$f-universal.o"
    "$tool" "$f-universal.o" -verify_arch arm64 x86_64
    "$tool" "$f-universal.o" -thin arm64 -output "$f-arm.o"
    "$tool" "$f-universal.o" -thin x86_64 -output "$f-x86.o"
    cmp "$f-aarch64.o" "$f-arm.o"
    cmp "$f-x86_64.o" "$f-x86.o"
done
```

四個來源物件都要通過逐位元組比對。測試物件已編譯，不表示在 macOS 上執行過測試。[Apple 對多架構檔案的說明](https://developer.apple.com/documentation/apple-silicon/building-a-universal-macos-binary)

### 在沒有 Mac 時先檢查架構驗收流程

以下測試在 POSIX 環境用上一節的實際音訊物件，建立暫存的套件目錄，交給 LLVM 檢查 CPU。目錄內是測試資料，不能作為可啟動的 Mac 程式。測試將同一份雙架構物件分別放到主檔、service、核心動態庫、框架、XPC 服務、內嵌應用程式、App Extension、plug-in 和含執行檔的 bundle。先要求 9 個都通過，再逐一換成單架構物件，確認 9 種缺漏均被攔下。同時驗證資源包、版本化框架、錯誤路徑和缺檔。

```sh
RD_TEST_MAC_OBJECTS="$(realpath "$out")" LIPO="$tool" python3 -B res/release/test_mac_bundle.py -v
```

測試不需簽章、不會啟動測試資料。若在 Windows 原生執行一般 Python 單元測試，POSIX 連結檢查會略過。未指定物件目錄時也會略過 LLVM 實測。詳細規格請見 [Apple 套件目錄結構](https://developer.apple.com/documentation/bundleresources/placing-content-in-a-bundle) 和 [CFBundleExecutable](https://developer.apple.com/documentation/bundleresources/information-property-list/cfbundleexecutable)。

## 取得 Mac 後的檢查

下列範例需在本機 Mac 和 Xcode 上針對自己的程式執行，本次只實測原始碼檢查、CPU 物件檔與模擬目錄。將 `--arch` 改為 arm64、x86_64 或 universal。依本專案的 Flutter 打包方式要求存在 `Contents/MacOS/service` 與 `Contents/Frameworks/liblibrustdesk.dylib`，並檢查主程式、服務、動態庫、框架和內嵌套件的架構，另檢查簽章完整性及主程式的音訊用途與權限欄位。未宣告的獨立工具、實際 TCC 授權、開發者身分、公證與 Gatekeeper 仍要獨立核對。[Apple 簽章說明](https://developer.apple.com/library/archive/technotes/tn2206/_index.html) · [公證說明](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution)

```sh
python3 -B res/release/mac_preflight.py --app ./RustDesk.app --arch arm64
xcrun stapler validate ./RustDesk.app
```

未來加入指定程式擷取時，額外執行 `python3 -B res/release/mac_preflight.py --require-process-taps`。目前會因缺少用途說明而回傳非零值。沒有這項功能的版本不應預先要求擷取權限。
