# 在 Jetson Nano 上建置 RustDesk Nexus

RustDesk Nexus 是基於 RustDesk 1.5.5 的非官方社群分支。

適用：Jetson Nano、L4T R32.7.x（Ubuntu 18.04、GLIBC 2.27）。官方的 arm64 安裝包在這個系統上裝不起來（依賴 18.04 沒有的
`gstreamer1.0-pipewire`；1.5.3 硬裝上去，`librustdesk.so` 也會因 `undefined symbol: fcntl64` 載入失敗），也沒有 Tegra 硬體編碼，
所以只重編這個函式庫，介面沿用官方安裝包裡的 Flutter 檔案。0.2.x 以官方 1.5.3 為基底，0.3.0 起是 1.5.5。
0.4.0 起同一個安裝包也能裝在 Jetson Orin NX（JetPack 6.2.1、L4T R36.4、Ubuntu 22.04）上，不必另外編；函式庫只需要 GLIBC 2.27。

只是要安裝的話不必自己編，直接用 Releases 頁面的 `.deb`。

## 需要的東西

- Rust 1.75
- vcpkg 的 libvpx、libyuv、libaom、opus（arm64-linux）
- 系統的 GStreamer 1.14 開發套件與 L4T 的 `nvv4l2*enc` 元件
- 使用與本次原始碼相符的 `bridge-artifact`，取出 `src/bridge_generated.rs` 與 `src/bridge_generated.io.rs`。
  工具版本、鎖檔修補和產生步驟見 [橋接工作流程](../.github/workflows/bridge.yml) 的預設組合。變更 FFI 後請換用對應產物。
- 官方 `rustdesk-1.5.5-aarch64.deb`（取其中的 Flutter 介面檔案與安裝腳本）

## 編譯

```bash
export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
cargo build --release --locked --jobs 2 --lib --features flutter,unix-file-copy-paste,jetson
```

產物是 `target/release/liblibrustdesk.so`，用它取代官方安裝包解開後 `usr/share/rustdesk/lib/librustdesk.so`。

4 GB 記憶體的 Nano 請用 `--jobs 2`，編譯時關掉瀏覽器等其他程式：`--jobs 4` 加上桌面程式曾把記憶體與 2 GB
置換空間用滿，機器失去回應。`--jobs 2` 一次完整的主程式重編約 20 分鐘。LTO 關閉、`codegen-units=16`
與上游的 release 設定不同，也是為了記憶體。

## 不把建置機的路徑編進函式庫

Rust 的 panic 位置、C 的 assert 訊息與 x11-dl 的函式庫目錄，都會把建置時的絕對路徑（含使用者名稱）編進
`librustdesk.so`。0.2.3 起發行版在原始碼根目錄這樣設定後再編譯：

```bash
export RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$PWD=/rustdesk"
install -D -m 755 jetson/scripts/relsrc-cc.sh ../tools/cc && ln -sf cc ../tools/c++
export PATH="$(cd ../tools && pwd):$PATH" CC=cc CXX=c++
```

- `--remap-path-prefix`：Rust 原始碼路徑改成 `/cargo/...`、`/rustdesk/...`，`$HOME` 那條收其餘路徑；同一路徑符合多條時以後面的為準。
- `relsrc-cc.sh`：Ubuntu 18.04 的 gcc 7 沒有 `-fmacro-prefix-map`，改讓位於目前目錄底下的 C/C++ 原始檔以相對路徑傳給編譯器（例如 kcp 的 `ikcp.c`）。
- 一併編譯的 OpenSSL 會記錄兩樣東西。一是 engines 與 modules 的目錄（`ENGINESDIR`、`MODULESDIR`），預設是它在 `target/` 底下的暫時安裝目錄；
  `relsrc-cc.sh` 把這兩個定義改成 `/usr/local/lib/engines-3`、`/usr/local/lib/ossl-modules`，也就是 OpenSSL 自己編譯時的預設位置。
  二是編譯指令，所以 `CC` 要寫成 `cc`、由 `PATH` 找到包裝腳本，不能寫絕對路徑。
- X11 開發套件若不是裝在系統目錄（例如另外解開的 sysroot），x11-dl 會把那個目錄編進去當成載入函式庫時第一個搜尋的位置。
  把相關的 `.pc`（xcursor、xft、xinerama、xtst）複製一份、`libdir` 改成 `/usr/lib/aarch64-linux-gnu`，放在 `PKG_CONFIG_PATH`
  最前面；連結時仍經 `LIBRARY_PATH` 找到開發檔。

改了 `RUSTFLAGS` 或 `CC` 會整個重編。打包時會比對一般帳號的家目錄。跨機建置或以 root 打包時，
請另用 `strings` 確認函式庫不含原建置者的私人路徑。

## 在 x86_64 電腦上交叉編譯

Nano 只有 4 GB 記憶體，主程式只能用一兩個工作編，一次 20～33 分鐘。`jetson/cross/` 是在 x86_64 Linux 電腦上用 Docker
編出同樣函式庫的設定，0.2.4 起的發行版用它編譯。電腦上只需要 Docker，其餘都在容器裡。

```bash
mkdir -p ~/rustdesk-cross/{image,tools,cargo,thirdparty} && cd ~/rustdesk-cross
cp <原始碼>/jetson/cross/{Dockerfile,arm64-dev.txt} image/ && cp <原始碼>/jetson/cross/build.sh .
docker build -t rustdesk-cross:bionic image/
install -m 755 <原始碼>/jetson/scripts/relsrc-cc.sh tools/cc
ln -sf cc tools/aarch64-linux-gnu-gcc && ln -sf cc tools/aarch64-linux-gnu-g++
# src/ 放原始碼；thirdparty/vcpkg/installed/arm64-linux 放在 Nano 上編好的 libvpx、libyuv、opus、aom
./build.sh            # 產物：src/target/aarch64-unknown-linux-gnu/release/liblibrustdesk.so
```

- 容器是 Ubuntu 18.04（x86_64）加 `crossbuild-essential-arm64`（gcc 7.5）與 arm64 的開發套件，版本與 Nano 的系統相同，
  編出來的函式庫需要的 GLIBC、GLIBCXX 與相依函式庫和在 Nano 上編的一樣。
- 建映像時 `libglib2.0-0`、`libgdk-pixbuf2.0-0`、`libgtk-3-0` 的安裝後腳本會印 `Exec format error`：它們要執行 arm64 的程式來產生快取檔。
  編譯只用到標頭與函式庫檔，不受影響。
- 原始碼掛在 `/rustdesk`、cargo 目錄掛在 `/cargo`，路徑本來就不含建置機的目錄，不必設 `RUSTFLAGS`；`tools/` 放在 `PATH` 最前面，
  `relsrc-cc.sh` 依呼叫時的名稱轉給 `/usr/bin/aarch64-linux-gnu-gcc`。
- pkg-config 的目錄要用目標專屬的 `PKG_CONFIG_LIBDIR_aarch64_unknown_linux_gnu`。設成不分目標的 `PKG_CONFIG_LIBDIR`，
  編譯過程中在 x86_64 上執行的建置程式會找不到主機的 OpenSSL。
- 需要調整功能或平行度時，執行[交叉編譯腳本](cross/build.sh) `build.sh [features] [jobs]`。
- 打包（`build-deb.sh`）與實測仍在 Nano 上做。

## 打包 .deb

```bash
bash jetson/scripts/build-deb.sh rustdesk-1.5.5-aarch64.deb target/release/liblibrustdesk.so "$(tr -d '\r\n' < VERSION)" out/
```

當 [VERSION](../VERSION) 為 `2.0.0` 時，會產生 `out/rustdesk-nexus-2.0.0-jetson-arm64.deb`。既有 Release 的舊檔名維持原樣。新包的桌面選單與套件說明標示 RustDesk Nexus，沿用的官方 Flutter 介面仍可能顯示 RustDesk 1.5.5。套件識別 `rustdesk`、`rustdesk.service`、啟動命令及設定路徑不變，可沿用原本的 ID 與設定。

使用相同上游版本的官方 arm64 底包。[打包腳本](scripts/build-deb.sh) 會保留 Flutter 介面，換入新函式庫，並排除 Ubuntu 18.04 無法載入的 DRM 元件。
檔案複製貼上需要 `fuse3` 或 `fuse` 提供的 `fusermount`，缺少時仍可安裝。

自 0.3.1 起，升級到最後才重啟服務。若從更早的版本或官方版升級，舊的移除腳本仍會先停服務。
在備有 Clang、Rust（含 `rust-lld`）及 `dpkg-deb` 的 Linux 上執行 [`bash jetson/scripts/test-build-deb.sh`](scripts/test-build-deb.sh) 可離線驗證打包結果，過程不會安裝服務。

## 執行期開關

見[各功能的停用開關](../README.zh-TW.md#改了什麼)。以系統服務執行時，請用 `systemctl edit rustdesk` 將 `Environment=...` 設在服務環境。

## 測試回退路徑

將建置功能 `jetson` 換成 `jetson-fault-test`，例如以 `RUSTDESK_JETSON_FAULT=h265:every20` 讓 H.265 每 20 張失敗一次。
其他格式見 [`Fault` 及其測試](../libs/scrap/src/common/jetson.rs)。正式版不含故障注入。

在 Linux 執行 `cargo test --locked -p scrap --lib --features wayland,jetson-fault-test` 可驗證指令解析。實際的編碼器切換仍需要 Jetson。

2026-12-05 以 1.5.3-nano.0.2.1 在 Nano（1920×1080）上測過六種情境：H.265、H.264、VP8 各在建立時失敗、以及第 30 張起失敗。
結果都照設計：H.264／H.265 退到硬體 VP8，並且不再提供 H.264／H.265；硬體 VP8 建立時失敗改用 libvpx，編碼中失敗則之後的
編碼器都改用 libvpx。測試程式直接呼叫 `scrap::codec::Encoder`（編碼器層級），沒有經過客戶端連線。

2026-12-07 以 1.5.3-nano.0.2.3 的 `jetson-fault-test` 版加 `RUSTDESK_JETSON_FAULT=h265:init`，以使用者身分執行 `--server`，
用 Windows 1.5.3 客戶端（偏好 H.265）實際連線：日誌出現 `Jetson H.264/H.265 initialization failed, using VP8`，之後改由硬體 VP8 編碼，
整段連線只建立這兩次編碼器，沒有 `switch due to codec changed`（0.2.2 會多重建一次）。

2026-12-11 以 0.2.15 的修改（測試包 1.5.3-nano.0.2.14.1）測「先重建再停用」。編碼器層級 21 個情境（H.265、H.264、VP8 各七種）都照設計：
`slow800@30` 等到那張、不重建；`slow2500@30` 在 2 秒時重建，重編的那張是關鍵幀；`every40` 每次都重建後繼續用；`every20` 重建 2 次後
第 3 次改用下一種；`delay2500`（每條流程都卡住）約 4.6 秒後改用下一種；`every400` 測 160 秒、重建 3 次，60 秒內沒有超過 2 次，繼續使用。
經客戶端連線（Windows 1.5.3、H.265、`h265:every900`、60 Hz 動畫 80 秒）：日誌出現兩次 `H.265 failed, restarting it` 與
`H.265 restarted, still in use`，第三次改用硬體 VP8，連線沒有中斷。

2026-12-17 以 0.3.0（官方 1.5.5 為基底，測試包 1.5.5-jetson.0.2.15.1）的 `jetson-fault-test` 版測客戶端連線（Windows 1.5.5、H.265、
`h265:every900`、60 Hz 動畫 80 秒）：第 900、1800 張出錯時重建後繼續用 H.265，第 2700 張（60 秒內第 3 次）改用硬體 VP8，
連線沒有中斷，和 0.2.15 相同。官方 1.5.4、1.5.5 沒有改 `codec.rs`、`jetson.rs`、`video_service.rs`，編碼器層級的情境沒有重跑。
