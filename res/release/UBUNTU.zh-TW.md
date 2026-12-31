# RustDesk Nexus 2.0.0 · Ubuntu x64 可攜版

RustDesk Nexus 是基於 RustDesk 1.5.5 的非官方社群分支。這份可攜版適用於 Ubuntu 22.04 或 24.04 的 x86-64 圖形桌面。尚未簽署，沒有自動更新。請保留解壓後的整個目錄，包含 `lib` 和 `data`，不要拿其中的檔案蓋過既有安裝。Jetson 和其他 ARM 裝置不能使用此版本。

Wayland 被控透過前景可攜程式與 GNOME 分享視窗，需在被控端同意連線、分享畫面，另開啟允許互動才有鍵鼠。隔離虛擬桌面的測試範圍不含實體 Linux 桌面、登入畫面、背景服務或硬體加速。Ubuntu 版尚無 Windows 麥克風直通功能。

**請先測滑鼠定位**　在完全沒有任何滑鼠點擊的巢狀 GNOME Shell 測試桌面，首次遠端點擊曾落在畫面左上角。先在本機空白桌面啟用滑鼠，再啟動 RustDesk，隔離環境已能正確操作。這項現象仍需實機複驗。X11 操控時，特定視窗尺寸也可能偏 1 像素。請先在測試帳號分享沒有重要按鈕的空白畫面，核對目標端游標和點擊位置。若位置不符，請中斷連線，勿用來執行不可回復的工作。

**已知問題**　舊預覽版在 X11 連到完全靜止的畫面時，預設繪圖偶爾停在黑畫面。請讓目標端改變畫面，例如移動一個空白視窗。若持續出現，在操控端的設定中取消「使用紋理繪製」，結束並重新開啟測試程式再連線。此設定只影響測試帳號的本機繪圖，可能增加 CPU 負擔。尚未在真實顯示卡上複驗。若仍無畫面，請中斷連線，避免在看不到內容時盲目輸入。

## 開啟前

使用非管理員帳號，建議先用乾淨的測試帳號。可攜式程式仍會讀取同一使用者的 RustDesk 設定，並可能與原有背景服務通訊。若已有 RustDesk 安裝或重要的遠端工作階段，請換用獨立測試機或虛擬機。

1. 在來源電腦比對外部 SHA-256 清單。確認來源後才將壓縮檔放到 Linux 上，解壓縮到新的空目錄。
2. 進入解壓後的 `rustdesk-nexus-2.0.0-ubuntu-x64` 目錄，檢查執行檔與核心相依。為了相容既有設定，執行檔仍叫 `rustdesk`。介面「關於」及 `data/flutter_assets/version.json` 顯示 Nexus 版本 2.0.0，`./rustdesk --version` 仍顯示用於連線協商的 RustDesk 核心版本 1.5.5。系統若有缺少的動態函式庫，請透過 Ubuntu 的套件管理員補足。
3. `./rustdesk --no-server` 可開啟操控端介面，並抑制在找不到既有服務時啟動新服務。一般桌面照常使用自身網路和 RustDesk 設定。離線驗收應使用專案內的隔離測試流程。

```sh
ldd ./rustdesk
ldd ./lib/librustdesk.so
cat data/flutter_assets/version.json
./rustdesk --version
./rustdesk --no-server
```

相依項目包括 GTK 3、X11、libxdo、PulseAudio、GStreamer、libopus、libyuv 和 libaom。libvpx 來自 Ubuntu 22.04 的 libvpx-dev，靜態連入核心，更新 libvpx 時需重建。附上專案授權、libvpx 的版權說明和 Flutter 套件授權資訊。請保留這些檔案。

可攜版不寫入系統安裝目錄，也不註冊服務。關閉程式後可以移除這份獨立目錄。請保留原有 RustDesk 設定。
