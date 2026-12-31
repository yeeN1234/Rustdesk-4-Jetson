<div align="center">

# RustDesk Nexus

**基於 [RustDesk](https://github.com/rustdesk/rustdesk) 的非官方社群分支**<br>
為 Jetson 提供硬體編碼，讓 Windows 上的麥克風與混音能傳到遠端桌面。

[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-blue)](LICENCE)
[![Platform: Jetson Nano | Orin NX](https://img.shields.io/badge/platform-Jetson%20Nano%20%7C%20Orin%20NX-76B900?logo=nvidia&logoColor=white)](#實測結果)
[![L4T R32.7 | R36.4](https://img.shields.io/badge/L4T-R32.7%20%7C%20R36.4-76B900)](#實測結果)
[![Upstream: RustDesk 1.5.5](https://img.shields.io/badge/upstream-RustDesk%201.5.5-orange?logo=rust)](https://github.com/rustdesk/rustdesk/tree/1.5.5)
[![Release](https://img.shields.io/github/v/release/yeeN1234/Rustdesk-4-Jetson?include_prereleases)](https://github.com/yeeN1234/Rustdesk-4-Jetson/releases)
[![GitHub stars](https://img.shields.io/github/stars/yeeN1234/Rustdesk-4-Jetson?style=flat&logo=github)](https://github.com/yeeN1234/Rustdesk-4-Jetson/stargazers)

[English](README.md) · **繁體中文**

</div>

## 版本與下載

**[RustDesk Nexus 2.0.0 下載與驗證表](https://github.com/yeeN1234/Rustdesk-4-Jetson/releases/tag/v2.0.0)** · 上游基底為 RustDesk 1.5.5。下載前請先確認平台、架構及實測範圍。[舊版下載](https://github.com/yeeN1234/Rustdesk-4-Jetson/releases/tag/v1.5.5-nexus.80) 保留 Windows .82 與 Android .81。

本專案原名 RustDesk for Jetson，由社群獨立維護。請從[本分支的 Releases](https://github.com/yeeN1234/Rustdesk-4-Jetson/releases) 取得已發行版本。GitHub 倉庫網址沿用原名。上游 RustDesk 團隊不負責發布或支援本分支。

| 平台 | 目前狀態 | 說明 |
|---|---|---|
| Jetson Nano、Orin NX | 已發行 ARM64 `.deb` | [安裝](#安裝) · [Tegra 編碼與實測](#實測結果) |
| Windows x64 | 既有安裝更新預覽 | [指定麥克風與混音](docs/windows-microphone-redirection.zh-TW.md) · [音訊量測](docs/audio-transport.zh-TW.md) · [既有安裝更新與回復](res/windows-mic-update/README.zh-TW.md) |
| Android ARM64 | 操控端預覽 | [ID 連線與麥克風直通](docs/android-microphone.zh-TW.md) |
| Ubuntu x64 | 可攜版預覽 | [22.04、24.04 測試範圍與限制](res/release/UBUNTU.zh-TW.md) |
| macOS | 已測上游版，暫無 Nexus 安裝檔 | [Intel Mac mini 對照紀錄](docs/mac-mini-intel.zh-TW.md) |

**改名與升級**　新 Release 標題以 `RustDesk Nexus` 開頭，安裝檔使用 `rustdesk-nexus-` 前綴。舊版下載連結和檔名保留。服務、執行檔與設定路徑沿用 RustDesk，讓既有安裝繼續讀取原本的 ID 與設定。請勿為改名清除設定或先移除舊版。[發行與相容性說明](docs/cross-platform-release.zh-TW.md)

## Jetson 重點

[Jetson 低延遲測試紀錄](docs/jetson-p0.zh-TW.md) 分列 H.265 解碼幀率、VP8 實見幀率、點擊回應和測試限制。

以下數據來自既有 Jetson 版本。1080p 動畫下，Nano 測得 42～47 fps，Orin NX 測得 54～59 fps。測試環境與不同版本的差異見[實測結果](#實測結果)。

- 官方 RustDesk 的 arm64 安裝包在 Jetson Nano（L4T R32.7、Ubuntu 18.04、GLIBC 2.27）上**裝不起來**：
  依賴的 `gstreamer1.0-pipewire` 在 18.04 沒有。1.5.3 硬裝上去，`librustdesk.so` 也會因 `undefined symbol: fcntl64` 載入失敗（1.5.5 沒有試）。它也沒有 Tegra 硬體編碼。
- 本專案以 Nano 的系統版本重編 `librustdesk.so`、加上 Tegra 硬體編碼，介面沿用官方 1.5.5，打包成可直接安裝的 `.deb`。
- **Jetson Orin NX**（0.4.0 起；JetPack 6.2.1、Ubuntu 22.04）：同一個 `.deb` 可直接安裝。1080p、H.265 硬體編碼實測：60 Hz 動畫 **54～59 fps**（0.2.15 是 35～37），每張編碼 7.5 ms（22 ms），畫面靜止時 RustDesk 3.5%、Xorg 2.3% CPU（21%、24%）。詳見[實測結果](#jetson-orin-nx)。
- 0.2.14 在 1080p、GNOME 桌面、H.265 硬體編碼下的實測（0.2.15 只改了硬體編碼出錯時的處理；以 RustDesk 1.5.5 為基底的 0.3.0，動畫 42～47 fps，畫面靜止時 CPU 8.5%）：

| 情境 | 結果 |
|---|---|
| 60 Hz 動畫（客戶端自訂 FPS 60） | **35～46 fps**，五次執行中三次在 44～46 |
| 畫面靜止 | RustDesk **9%**、Xorg 8% CPU（一顆核心＝100%；0.2.13 是 42%、41%） |
| 打字這類單次重畫 | 每次都擷取得到，程式畫完後平均 31～34 ms（0.2.9 以前可能慢一拍，等下一次重畫才出現） |
| 拖曳視窗 | 遠端指標不再越拖越落後 |

- 各編碼的比較（以 0.2.0 量得；硬體編碼之後的進展見[實測結果](#實測結果)）：

| 編碼（客戶端選擇） | 客戶端 FPS | RustDesk 程序 CPU（一顆核心＝100%） | 整機 CPU |
|---|---:|---:|---:|
| **H.265 硬體**（「自動」的選擇） | **28–30** | **42%** | 45% |
| **H.264 硬體** | **29** | **42%** | 45% |
| **VP8 硬體** | **28–29** | **42%** | 44–45% |
| VP9 軟體 | 6–7 | 96% | 52% |
| AV1 軟體 | 8–9 | 94% | 51% |

> [!WARNING]
> **使用前請先看。** 只在一台 Jetson Nano 和一台 Jetson Orin NX 上測過，完整清單見[限制](#限制)。

> [!NOTE]
> 與 RustDesk 官方無關，官方不提供此分支的支援。授權同上游，為 AGPL-3.0（見 [LICENCE](LICENCE)）。
> 基於 RustDesk 1.5.5（0.2.x 是 1.5.3）；官方原本的 README 請看[上游 1.5.5](https://github.com/rustdesk/rustdesk/blob/1.5.5/README.md)。

## 目錄

- [安裝](#安裝)
- [改了什麼](#改了什麼)
- [實測結果](#實測結果)
- [限制](#限制)
- [從原始碼建置](#從原始碼建置)
- [系統調校](#系統調校)
- [檔案結構](#檔案結構)
- [版本號](#版本號)

## 安裝

從 [2.0.0 發行頁](https://github.com/yeeN1234/Rustdesk-4-Jetson/releases/tag/v2.0.0) 下載 Jetson 專用 DEB 與 SHA256SUMS，放在同一個目錄。以下指令會先核對校驗值，再安裝。

```bash
grep '  rustdesk-nexus-2\.0\.0-jetson-arm64\.deb$' SHA256SUMS | sha256sum -c - &&
  sudo apt install ./rustdesk-nexus-2.0.0-jetson-arm64.deb
systemctl is-active rustdesk                        # 顯示 active 即安裝成功
```

- 檔名前的 `./` 不能省，否則 apt 會把它當成套件名稱去找。請用 `apt install`，不要用 `dpkg -i`。
- 套件名稱與官方相同（`rustdesk`），會取代已安裝的官方版本；ID、密碼、伺服器等設定保留。
- 若已裝同版號的舊名稱套件，想更新桌面顯示名稱，可執行 `sudo apt install --reinstall ./檔名.deb`，將檔名換成實際名稱。重裝會短暫中斷遠端連線，無須先移除或清除設定。
- 安裝後 `rustdesk` 系統服務會啟用並啟動，開機自動執行。
- 依賴都是 L4T 映像內建的套件，離線也能安裝（在 Nano 上確認過；測試用的 Orin NX 原本裝過官方版，也沒有另外下載套件，全新的 JetPack 6 映像沒有驗證）。
- 移除：`sudo apt remove rustdesk`（`purge` 會一併刪除 `/root/.config/rustdesk`）。
- 升級：下載新版 `.deb`，再執行一次同樣的 `apt install`。從 0.2.4 以前的版本升上來時會出現一行 `rm: cannot remove '/etc/systemd/system/rustdesk.service'`，是舊版自己的移除腳本印的，不影響結果；從 0.2.5 以後的版本升級不會出現。升級時若有遠端連線，連線只在安裝的最後一步中斷幾秒，客戶端會自己連回（實測約 4 秒）。這是 0.3.1 起的行為：從 0.3.0 以前的版本或官方版升上來的那一次，服務仍會先停約 15 秒，要手動重新連線。
- 沒有自動更新，新版要自己到 Releases 下載。RustDesk 內建的更新檢查對象是官方版本，不是本專案，0.4.1 起不再檢查，首頁不會出現更新提示（設定裡的「啟動時檢查更新」因此沒有作用）；官方的 arm64 安裝包在 Ubuntu 18.04 上裝不起來（Orin NX 上裝得起來，但會換掉本版，也沒有硬體編碼），請勿從那裡更新。

> [!IMPORTANT]
> 用過本專案舊版（1.2.0 線）`install-permanent.sh` 的機器，先移除它留下的 systemd drop-in，否則服務仍會啟動舊執行檔：
> `sudo rm /etc/systemd/system/rustdesk.service.d/jetson.conf && sudo systemctl daemon-reload`

自建伺服器與固定密碼可在介面設定，或用命令列：

```bash
sudo rustdesk --option custom-rendezvous-server <你的伺服器>
sudo rustdesk --option key <伺服器公鑰>
sudo rustdesk --password <固定密碼>
```

0.2.1 跑這些指令會在使用者的設定目錄留下 root 擁有的檔案，升級後的處理見 [CHANGELOG](CHANGELOG.md) 的 0.2.2。

## 改了什麼

| 項目 | 位置 | 說明 | 停用方式 |
|---|---|---|---|
| **硬體 VP8／H.264／H.265** | `libs/scrap/src/common/jetson.rs`、`codec.rs`、`src/server/video_service.rs` | GStreamer 的 `nvv4l2vp8enc`／`nvv4l2h264enc`／`nvv4l2h265enc`。客戶端選單出現 H264、H265，「自動」選 H.265；連線中可切換、可調碼率 | `RUSTDESK_JETSON_VP8=0`、`RUSTDESK_JETSON_H26X=0` |
| **出錯時退回** | 同上 | 某一張出錯或超過 2 秒，換新的硬體編碼流程重編同一張，畫面從關鍵幀接下去。重編仍失敗、或 60 秒內第 3 次，H.264／H.265 才改用硬體 VP8，並停止提供到程序重啟；硬體 VP8 則改用 libvpx | — |
| **滑鼠移動合併** | `src/server/connection.rs` | 佇列中連續的滑鼠移動只處理最新一筆，按鍵與滾輪順序不變。解決拖曳視窗時遠端指標越拖越落後 | `RUSTDESK_MOUSE_COALESCE=0` |
| **遠端桌面低延遲排程** | `libs/base/src/{adaptive_fps,latency,presentation}.rs` | 操控端優先處理鍵鼠及麥克風，積壓消退後逐步恢復 FPS，略過過時影格的畫面更新。被控端優先傳送控制回應。要和原版比較，請在兩端各自設置環境變數並重新啟動程式。 | `RUSTDESK_LOW_LATENCY=0` |
| **只讀得到一半的畫面（最多約 30 fps、打字後畫面慢一拍）** | `libs/scrap/src/x11/flipping.rs`、`repaint.rs`、`capturer.rs` | 在 Nano 的 GNOME 桌面上，OpenGL 用翻頁交換時，合成器每出兩張畫面，X 只讀得到其中一張：擷取只拿得到一半，單獨一次重畫（打一個字）可能要等下一次重畫才擷取得到。擷取畫面期間，經驅動的 NV-CONTROL 擴充把翻頁關掉（不需要 root、不改設定檔），結束後設回（服務重啟時也會；被強制結束的，由下一個 `--server` 啟動時設回），每張畫面都讀得到。設不成時才用 0.2.10、0.2.11 的補畫：合成器出一張後，改螢幕右下角一個像素讓它再出一張 | `RUSTDESK_X11_NO_FLIP=0`（改用補畫）、`RUSTDESK_X11_REPAINT_NUDGE=0`（不補畫） |
| **讀畫面與轉換、編碼重疊執行，且畫面有變才讀** | `libs/scrap/src/x11/ahead.rs`、`capturer.rs` | 向 X 讀一張畫面（1080p 約 10 ms）、轉色彩、等硬體編碼原本依序執行，每張約 31 ms；畫面沒變時每秒仍讀到 60 次（RustDesk 與 Xorg 合計約 0.8 顆核心，編碼器也跟著每秒編 25 張）。現在由另一個執行緒用自己的 X 連線，在 DAMAGE 擴充通知畫面有變時才讀，並和上一張的轉換、編碼同時進行；三塊共享記憶體輪流使用。閒置的桌面每秒約讀 4 次。發現有變化卻沒通知時，改回由擷取迴圈定時讀。改用上一列的補畫時不啟用 | `RUSTDESK_X11_CAPTURE_AHEAD=0` |
| **編碼器時脈（Orin NX）** | `src/platform/jetson_clocks.rs`、`src/platform/linux.rs` | Orin NX 的硬體編碼器（NVENC）與它搭配的影像合成器（VIC）時脈依負載調整，RustDesk 一次只交一張，時脈一直停在最低的 115.2 MHz，每張要 22 ms。服務看到自己啟動的 `--server` 開著編碼器時，把兩者的最低時脈設成最高（793.6、729.6 MHz），編碼器不再使用 5 秒後放回。要放回的值另外寫在 `/run/rustdesk-jetson-clocks`，服務被強制結束時由下次啟動的服務放回，重開機也會還原。別人已經調高的最低時脈（`jetson_clocks`、手動設定）不會動。devfreq 沒有 `.nvenc` 節點的機型（例如 Nano）不啟用 | `RUSTDESK_JETSON_CLOCKS=0` |
| **太早的畫面變化通知（Orin NX）** | `libs/scrap/src/x11/ahead.rs` | Orin NX 在畫面還沒畫完時就送出 DAMAGE 通知：通知後馬上讀常讀到舊畫面，後面的變化又沒有通知，0.3.1 以前一分鐘內就不再相信通知，畫面靜止時也改回每秒讀 60 次。發現這種情形之後，改成通知後 4 ms 才讀，讀到沒變就 4 ms 後再讀一次；畫面有變時在 16、32、64 ms 後再讀。60 秒內又發現 3 次沒通知的變化，才改回定時讀。Nano 上沒有發生過，行為不變 | `RUSTDESK_X11_CAPTURE_AHEAD=0`（整個預先讀畫面都關掉） |
| **共享記憶體殘留** | `libs/scrap/src/x11/capturer.rs`、`ahead.rs` | 讀畫面用的共享記憶體只在正常結束時移除；`--server` 每次被強制結束或被換掉（重啟服務、升級、登出）就留下一塊到重開機，1080p 每塊 8 MB（0.2.13 是三塊）。現在 X 附掛之後立刻標記為待移除 | — |
| **動畫游標** | `src/platform/linux.rs` | 忙碌游標（開程式時的箭頭加轉圈）改由 libXcursor 從游標主題逐格讀出。XFixes 只回報 1×1 空白影像，原本會讓滑鼠消失 | — |
| **`--cm` 使用使用者的 HOME** | `src/platform/linux.rs` | 連線管理視窗改以 `sudo -H` 啟動；Ubuntu 18.04 的 sudo 否則沿用 `HOME=/root`，讀不到使用者設定（例如介面語言） | — |
| **`sudo rustdesk` 使用 root 的 HOME** | `src/platform/linux.rs`、`src/core_main.rs` | Ubuntu 18.04 的 sudo 沿用使用者的 HOME，`sudo rustdesk --option`／`--password` 原本會在使用者的設定目錄留下 root 擁有的檔案；使用者身分的 `--server` 讀不到，之後設定不再存檔、固定密碼被拒 | — |
| **`.deb` 依賴** | `jetson/scripts/build-deb.sh` | 只換掉官方安裝包的 `librustdesk.so`；拿掉 18.04 沒有的 `gstreamer1.0-pipewire`、沒用到的 `curl`，以及 1.5.5 新附的 `libdrmtap`（DRM 擷取用，要 GLIBC 2.34；本版沒有 DRM 擷取） | — |

- 硬體編碼以 cargo feature `jetson` 開啟。沒有 L4T 的 GStreamer 編碼元件時自動改用軟體編碼。
- 停用開關主要供測試。以系統服務執行時要設在服務的環境（`sudo systemctl edit rustdesk`），這種用法本版尚未實測。
- 客戶端不需修改；以 Windows 官方 RustDesk 驗證，0.2.x 用 1.5.3，0.3.0 用 1.5.5。

## 實測結果

**測試機：** Jetson Nano（Tegra210、4 GB）· L4T R32.7.1 · Ubuntu 18.04（Unity 桌面）· 1920×1080 · 區網 · Windows 官方 1.5.3 客戶端

**方法：** 桌面跑 60 Hz 的動態負載（`jetson/scripts/desktop-workload.py`），以 tegrastats 取樣 100 秒（`jetson/scripts/measure.sh`）；客戶端 FPS 由畫質監測讀出。每種編碼量一輪。

| 編碼 | 伺服器每張編碼時間 | 客戶端 FPS | 程序 CPU | 整機 CPU | 頻寬 |
|---|---:|---:|---:|---:|---:|
| H.265 硬體 | 13.8 ms | 28–30 | 42.4% | 44.7% | 約 400 kB/s |
| H.264 硬體 | 13.3 ms | 29 | 42.4% | 45.0% | 約 450 kB/s |
| VP8 硬體 | 15.9 ms | 28–29 | 41.6–42.0% | 44.1–44.8% | 約 360–400 kB/s |
| VP9 軟體 | — | 6–7 | 95.5% | 51.7% | — |
| AV1 軟體 | — | 8–9 | 93.5% | 50.8% | 約 50 kB/s |

- **幀率受限於伺服器端，不是客戶端設定。** 上表以 0.2.0 量得。當時把客戶端自訂 FPS 調到 65，H.265 仍是 28–31 fps：擷取、轉換與等待硬體編碼（約 14 ms）串行執行，一輪約 33 ms。之後各版的進展見下表。

**各版本的張數**（同樣的 60 Hz 負載，GNOME 工作階段、H.265 硬體編碼、客戶端自訂 FPS 60；多次執行的範圍）：

| 版本 | 客戶端 FPS | 當時的限制或改動 |
|---|---:|---|
| 0.2.11 以前 | 20～29 | X 只讀得到合成器一半的畫面 |
| 0.2.12 | 31～33 | 擷取期間關掉 OpenGL 翻頁，每張畫面都讀得到 |
| 0.2.13 | 37～45 | 另一個執行緒在編碼上一張的同時讀下一張 |
| 0.2.14 | 35～46（五次中三次 44～46） | X 通知畫面有變才讀；畫面靜止時 RustDesk 加 Xorg 的 CPU 由 83% 降到 17% |
| 0.3.0 | 42～47（五次都是） | 基底換成 RustDesk 1.5.5；擷取與編碼沒有改 |
| 0.4.0 | 42～46（五次都是；同一天的 0.3.0 是 39～46） | 支援 Orin NX；Nano 上沒有改變 |
| **0.4.1** | **31～46**（十次中六次 40～46，兩次 38～44，兩次 31～38） | 1080p 的擷取與編碼沒有改，偏低的幾次原因沒有查；1366×768 這類寬度改走硬體編碼（49～54 fps） |

- 現在的限制是主迴圈（每圈約 22 ms：轉換加等待編碼，約 45 fps），以及較慢的那幾次合成器交給 X 的不同畫面張數（每秒 37～48 張）。
- 要超過 30 fps 需把客戶端的自訂 FPS 調高，CPU 與頻寬隨之增加（這個測試約 6 Mbit/s）。
- **功能**（在 Nano 上）：鍵盤逐字輸入（含所有 Shift 符號）、剪貼簿雙向（含中文）、檔案傳輸雙向（8 MB 隨機檔 sha256 相符）、連線中切換編碼、忙碌游標顯示都已實測。音訊服務有啟動並擷取，但沒有實際聽。
- 舊版（1.2.0 線）的量測與拖曳延遲數據在 [`jetson/archive-1.2.0/docs/BENCHMARK.md`](jetson/archive-1.2.0/docs/BENCHMARK.md)：與官方 1.2.0 相比 FPS 20.6 → 28.0、`--server` CPU 120.8% → 41.2%、拖曳時指標落後由 18 秒降到 10 ms。

### Jetson Orin NX

**測試機：** Jetson Orin NX 8 GB · JetPack 6.2.1（L4T R36.4.4）· Ubuntu 22.04、GNOME 42（Xorg）· 1920×1080 120 Hz · 區網 · Windows 客戶端自訂 FPS 60 · H.265 硬體編碼

**方法：** 同樣的 60 Hz 負載，各 5 次；畫面靜止時的 CPU 以 `top` 取 25 秒；整機耗電（VDD_IN）由 tegrastats 讀出。

| | 0.2.15 | 0.4.0 |
|---|---:|---:|
| 60 Hz 動畫 | 35～37 fps | **54～59 fps** |
| 每張編碼 | 22.3 ms | 7.5～7.8 ms |
| 畫面靜止：RustDesk／Xorg CPU | 21%／24% | **3.5%／2.3%** |
| 整機耗電：動畫／連線中畫面靜止 | 6.5 W／5.6 W | 7.3 W／5.2 W |

- 0.2.15 以官方 1.5.3 為基底，擷取與編碼的程式和 0.3.1 相同。0.4.0 用測試包 `1.5.5-jetson.0.3.1.1` 量測，和發行版是同一個函式庫。沒有連線時整機 4.8 W。
- 連線後 1 秒內調高編碼器時脈，斷線 5 秒後放回。約 25 分鐘的連線中發現 1 次沒通知的變化，就是啟用「太早的通知」處理的那一次，之後沒有改回定時讀。

**其他編碼與解析度（0.4.0，2026-12-21，同一台機器，經系統服務連線）：**

| | 60 Hz 動畫 | 每張編碼 |
|---|---:|---:|
| H.264，1920×1080 120 Hz（3 次） | 53～58 fps | 8.0～8.5 ms |
| H.265，1920×1080 60 Hz（2 次） | 58～59 fps | 7.3～7.4 ms |
| H.265，1280×720 60 Hz（4 次） | 56～59 fps | 3.9～4.3 ms |
| H.265，3840×2160 60 Hz（1 次） | 19～20 fps（客戶端的限制，見下） | 20～21 ms |

- 全部是硬體編碼。連線中用 `xrandr` 切換解析度，每次編碼器都重建，連線不中斷。
- 4K 的 19～20 fps 不是 Orin NX 的上限：測試用的 Windows 客戶端在 4K 時自己把要求的 FPS 降到 19～22，當時 Orin NX 每秒讀得到約 37 張新畫面。Orin NX 本身在 4K 的上限沒有量到。

**手動功能測試（Orin NX，0.4.0）：**

- 剪貼簿：文字雙向都一致（含中文）。
- 鍵盤：字母、數字、標點、Shift／Ctrl／Alt 組合、Enter、Tab、Backspace、Esc、Delete、Home、Page Down、方向鍵、F5 共 27 次按鍵都正確。按鍵是在 Windows 客戶端用程式逐鍵送出的，不是實體鍵盤；輸入法打字沒有測。
- 檔案傳輸：5 MB 的檔案雙向各一次，兩邊 SHA-256 相同。

## 限制

- 只在**一台** Jetson Nano 和**一台** Jetson Orin NX 上測過；每組數據為**單輪**量測。
- Nano 適用 L4T R32.7（Ubuntu 18.04），Orin NX 適用 L4T R36.4（Ubuntu 22.04），都只支援 X11。不支援 Wayland 擷取（函式庫在 Ubuntu 18.04 上編譯，18.04 沒有所需的 PipeWire 套件）。
- Orin NX：只在一片 8 GB 模組、GNOME 工作階段測過。沒有在 Orin NX 上測的：客戶端選 VP8 時的行為（Orin NX 沒有 VP8 硬體編碼器）、登入畫面、多螢幕、輸入法打字、音訊、全新的 JetPack 6 映像、其他 Orin 模組（Orin Nano 沒有硬體編碼器）。4K 的 fps 受測試用客戶端限制，Orin NX 本身的上限沒有量到。連線編碼時兩個時脈維持最高，動畫測試時整機多耗約 0.8 W；最低時脈放回之後，實際時脈要等調節器下次依負載調整才會降下來。
- 畫面寬、高都是偶數才走硬體（0.4.0 以前寬度還要是 8 的倍數，1366×768 會改用軟體編碼）。寬度不是 8 的倍數的尺寸：在 Orin NX 上直接對編碼器測過 7 種；實際連線只在 Nano 上測過 1366×768 的 H.265。
- 幀率受限於伺服器端，見上。
- 擷取畫面期間關掉 OpenGL 翻頁（見[改了什麼](#改了什麼)）只在 GNOME 工作階段、1080p 測過，Unity 工作階段、登入畫面、4K 與多螢幕沒有測；連線期間本機螢幕會不會撕裂也沒有確認。RustDesk 在連線中被強制結束時，翻頁會維持關閉到服務啟動下一個 `--server`；從 0.2.12 在連線中升級上來的那一次，會維持關閉到登出或重開機。改用補畫時，螢幕右下角有一個像素固定是接近黑色，GNOME「活動」總覽開著時補畫沒有作用。
- 由另一個執行緒在 X 通知有變時讀畫面（0.2.13、0.2.14）只在 GNOME 工作階段、1080p、硬體 H.265 測過，4K、登入畫面、Unity 工作階段與軟體編碼沒有測；沒通知的變化改回定時讀的那條路，測試中沒有觸發過。
- release 設定關閉 LTO、`codegen-units=16`，與上游不同（4 GB 記憶體的限制）。
- 系統服務：0.2.2 已實測 `.deb` 從 0.2.1 升級（不需下載套件）、服務啟用並執行、`--server` 與連線管理視窗以使用者身分和使用者的 HOME 啟動、`sudo rustdesk --option`／`--password` 設定成功。經服務以密碼連線後，H.264、H.265、VP8 都由硬體編碼，「自動」選 H.265；60 Hz 動態負載下 H.265 約 29 fps、每張約 14 ms，VP8 約 29 fps、約 16 ms，與以使用者身分直接執行時相同。上表其他數據與功能測試是以使用者身分直接執行量得。
- 登入畫面：0.3.0 實測登出後約 5 秒客戶端自己連回登入畫面（硬體 H.265），登入後約 1.5 秒連回桌面。未驗證：開機後還沒有人登入時連線、重開機後自動連線。硬體編碼出錯只用注入的故障測過（編碼器層級與客戶端連線，見 [BUILD.md](jetson/BUILD.md#測試回退路徑)）；未量測：端到端延遲、客戶端解碼負擔、畫質比較、長時間穩定度、Nano 的功耗（電源感測器要 root 才讀得到）。

## 從原始碼建置

在 Nano 上編譯 `librustdesk.so`，或在 x86_64 電腦上用 Docker 交叉編譯（`jetson/cross/`），再用 `jetson/scripts/build-deb.sh` 換進官方安裝包。步驟見 [jetson/BUILD.md](jetson/BUILD.md)，包括 Flutter 橋接程式碼的產生方式（每換一次官方版本都要重新產生）。一次完整的主程式重編約 20 分鐘（`--jobs 2`）。

## 系統調校

以下是 Jetson 上的系統設定，不屬於 RustDesk 程式，安裝套件不會自動套用。數據來自 1.2.0 線的量測。

### compton 改用 xrender 後端

JetPack 預設的 LXDE 桌面以 `compton --backend glx -b` 啟動合成器；在 Nano 上 glx 後端拖慢的幅度比換編碼格式還大（1080p、H.265：glx 29.1 fps、xrender **34.0 fps**，整機 CPU 48.5% → 37.4%）。只對目前使用者改用 xrender：

```bash
mkdir -p ~/.config/autostart
cat > ~/.config/autostart/nvlxde-compton.desktop <<'EOF'
[Desktop Entry]
Type=Application
Name=Compton (X Compositor)
Exec=compton --backend xrender -b
OnlyShowIn=LXDE
EOF
pkill -x compton; compton --backend xrender -b
```

刪掉該檔後重新登入即可回到預設。細節見 [`jetson/archive-1.2.0/docs/BENCHMARK.md`](jetson/archive-1.2.0/docs/BENCHMARK.md)。

### 介面中文顯示成方塊

RustDesk 的 Flutter 介面在 Linux 上只依序使用 Roboto、Ubuntu、Cantarell、DejaVu Sans 等字型，這些都沒有中文字，官方 1.5.3 也一樣。做法是把已安裝的 Noto Sans CJK 繁中字型複製一份並改名為「Cantarell」：

```bash
pip3 install --user fonttools
python3 jetson/scripts/make-cjk-font.py ~/rustdesk-cjk-font
sudo jetson/scripts/install-cjk-font.sh ~/rustdesk-cjk-font
```

副作用：其他程式若指定 Cantarell 字型，會拿到這份中文字型。移除：`sudo rm -r /usr/share/fonts/opentype/rustdesk-cjk && sudo fc-cache -f`。

## 檔案結構

| 路徑 | 內容 |
|---|---|
| `libs/scrap/src/common/jetson.rs` | Tegra 硬體編碼 |
| `libs/scrap/src/x11/flipping.rs`、`ahead.rs`、`repaint.rs` | 擷取畫面：關 OpenGL 翻頁、畫面有變才讀、補畫 |
| `src/platform/jetson_clocks.rs` | 編碼時的編碼器時脈（devfreq 有 `.nvenc` 節點的機型，例如 Orin NX） |
| `jetson/BUILD.md` | 建置、打包與回退測試 |
| `jetson/scripts/` | 打包（`build-deb.sh`）、量測、中文字型 |
| `jetson/archive-1.2.0/` | 舊版（1.2.0 線、0.1.x）的文件、補丁、腳本與量測記錄 |
| `CHANGELOG.md`、`VERSION` | 本專案的修改紀錄與版本號 |

## 版本號

各平台從 [`2.0.0`](VERSION) 起共用 Nexus 版本號。修正問題時用 `2.0.1`，新增相容功能時用 `2.1.0`，有不相容變更時才升為 `3.0.0`。正式標籤採用 `v2.0.0` 格式。Rust 核心保留上游版本 `1.5.5` 供連線協商。

歷史版本沿用原下載連結，包括 Jetson 的 `-jetson.` 和 `-nano.` 系列、早期的 [`v0.1.2`](https://github.com/yeeN1234/Rustdesk-4-Jetson/releases/tag/v0.1.2) 及 Windows、Android 的四段式編號。

## 星星數變化

[![Star History Chart](https://api.star-history.com/svg?repos=yeeN1234/Rustdesk-4-Jetson&type=Date)](https://star-history.com/#yeeN1234/Rustdesk-4-Jetson&Date)
