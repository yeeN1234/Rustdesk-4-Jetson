# RustDesk Nexus 跨平台發行與驗證

RustDesk Nexus 是基於 [RustDesk 1.5.5](https://github.com/rustdesk/rustdesk/tree/1.5.5) 的非官方社群分支。專案由社群獨立維護，從 Jetson 硬體編碼延伸至桌面互連與音訊直通。[2.0.0 各平台下載與驗證結果](https://github.com/yeeN1234/Rustdesk-4-Jetson/releases/tag/v2.0.0)依版本列出安裝及測試範圍。下方的歷史測試紀錄截至 2026 年 12 月 30 日。

[音訊測試](audio-transport.zh-TW.md) · [Windows 更新與回復](../res/windows-mic-update/README.zh-TW.md) · [Ubuntu 使用說明](../res/release/UBUNTU.zh-TW.md) · [重跑驗收](../res/release/README.md)

## 專案名稱與相容性

| 項目 | 規則 |
|---|---|
| 專案與程式顯示名稱 | **RustDesk Nexus**，註明「基於 RustDesk 的非官方社群分支」。英文用 “RustDesk Nexus is an unofficial community fork based on RustDesk.” |
| Release | 本版標籤為 `v2.0.0`，標題為 `RustDesk Nexus 2.0.0`。每日版維持 `RustDesk Nexus nightly`。首段說明本分支與上游的關係，再列出支援平台、安裝方式、校驗值和已知限制。 |
| 下載檔 | 新的公開安裝檔使用 `rustdesk-nexus-` 加版本、平台或架構與副檔名。保留內部建置名稱、固定中繼資料檔名、已發布檔案和歷史連結。 |
| 維護位置 | [本分支 Releases](https://github.com/yeeN1234/Rustdesk-4-Jetson/releases) 沿用原倉庫網址。舊版 RustDesk for Jetson 仍可由原連結取得。 |

**既有使用者原機升級**　保留內部 `RustDesk` 和 `rustdesk` 識別，包含服務、程式路徑、帳號設定目錄、Debian 套件名、行動平台與 macOS 識別，以及 `rustdesk://` 連結。直接升級可沿用原有 ID 與設定。全新裝置各自建立 ID。不要把其他電腦的設定或憑證打進安裝包。發行前要驗證升級與回復，包含 ID、伺服器、設定及原有裝置選擇。

**歷史預覽**　Jetson 沿用上游 Flutter 介面。Windows R12 更新器與 Ubuntu preview.2 的封裝名稱已更新，內含先前驗證的程式。這些版本的視窗可能仍顯示 RustDesk。新編譯的客戶端和已驗證的舊程式要分開標示。

**音訊裝置**　保留 VB-CABLE 及現有測試驅動的端點名稱。更動既有端點會影響會議軟體記住的裝置，另行驗證後再決定。

## 2.0.0 以前的測試紀錄

「可試用」表示已有本機檔案且通過所列測試。測過某個方向，只能支持該方向的結論。表格各列可能使用相同測試，數字不相加。

| 平台與用途 | 本輪實際做過 | 仍需驗證 |
|---|---|---|
| Windows x64 更新 | 91 個封裝檔案，更新程式的封包、現有安裝唯讀檢查及模擬回復。實際 Windows WASAPI 程序回送、加密回環、VB-CABLE 量測。[數據](audio-transport.zh-TW.md) | 正式簽章、兩台新版電腦互連、兩支實體麥克風、實際更新及還原。這次未重啟正在使用的服務。 |
| Windows 自有驅動 | 建置兩對獨立 WaveRT 端點，INF、API、目錄檔檢查與記憶體路由測試。SignTool 拒絕未簽章包。 | 未載入核心。簽章、HVCI、硬體測試、安裝與移除通過前不向使用者發放。[簽署計畫](../res/windows-audio-driver/README.zh-TW.md) |
| Ubuntu 22.04 ↔ 24.04 x64 | Flutter 桌面程式、可攜包、雙向 X11 登入核准、畫面、點擊、按鍵與斷線。單一套件支援兩個測試環境。 | 預設紋理繪製在完全靜止的畫面偶發黑屏。需實機確認 GPU、縮放、多螢幕、服務與登入畫面。 |
| Wayland 操控 → X11 被控 | 兩版 Ubuntu 分別啟動原生 GTK Wayland 視窗，停用 Xwayland。使用巢狀 Sway 控制另一版本的 X11 虛擬桌面。 | 操控端的顯示、指標、鍵盤都在合成環境測試。尚無實機桌面、輸入法、特殊鍵及剪貼簿的結論。 |
| Wayland 被控 | 22.04 的 Sway 及 24.04 的 Mutter 都能透過 scrap、ScreenCast 與 PipeWire 擷取測試畫面。Mutter 另驗證唯讀、允許遠端操作和關閉授權。Debian 13 的 KWin 6 在隔離虛擬機完成 RemoteDesktop 元件測試。 | 24.04 的 Sway 純軟體環境和 KWin 5.27 巢狀被控端未通過擷取。未驗證實體 GPU 或系統列手動撤權。 |
| Linux 音訊 | Windows 與 Ubuntu 兩版雙向交換 9,600 個合成音封包，另和模擬 ARM64 交換 4,800 包。另由 Windows 傳入私有 PipeWire，兩版 Ubuntu x64 原生解碼共 14,400 包，加上模擬 ARM64 解碼 7,200 包，合計 21,600 包並檢查輸入隔離。 | 合成音測試使用獨立程序。Linux 的 RustDesk 麥克風直通、混音選單及權限尚未接入。 |
| 連入 24.04 的 GNOME 測試桌面 | 同一份 Ubuntu 應用程式，從 22.04 與 24.04 的 X11、Sway，以及 24.04 的 GNOME Shell 和 KWin 操控。核對畫面、鍵鼠與斷線。 | 特定視窗尺寸偏 1 像素。首次啟用滑鼠前，巢狀 GNOME Shell 第一個點擊可能落錯位置，列為發行前待解問題。 |
| 一般 Linux ARM64 | 非 Tegra 核心、GLIBC 2.27，QEMU 執行 52 項挑選測試。 | 未製作可供一般 ARM 桌面安裝的套件，也未在實體 ARM 裝置執行。 |
| Jetson Nano／Orin NX | ARM64 測試用 deb、GLIBC 2.27、Tegra 管線及套件內容檢查。QEMU 執行 63 項挑選測試。 | 新包未部署至板子。過往 FPS 不能作為這個新包的結果，重新量測 32 FPS 低谷仍是獨立驗收項。 |
| macOS Apple Silicon／Intel | 音訊處理模組與測試各編成兩種 CPU 的 Mach-O 物件。兩組合併為 Universal 再拆分，4 檔逐位元組相同。讀取原始 Info.plist 與 Release 權限，測缺少欄位時的攔截。 | 缺 Mac、Xcode 簽署與真實桌面驗證。沒有可安裝的 .app 或 .dmg。 |
| Web | 沿用既有橋接方式，未新增公開橋接介面。 | 獨立 Web 客戶端沒有直通功能，此次未納入下載。 |

### 怎麼判讀 Linux 結果

- **相容性**　原本在 22.04 建置的核心動態依賴 `libvpx.so.7`，無法直接載入使用 `libvpx.so.9` 的 24.04 環境。本機預覽改用 22.04 的 libvpx 靜態庫，核心最高 GLIBC 需求為 2.34。這解決兩個測試映像的載入問題。維護時須追蹤 libvpx 安全更新並重新建置。
- **測試範圍**　Linux Flutter 測試 218 通過、1 項 Web 測試略過。跨版核心執行 40 個 Rust 測試與 12 個 scrap 測試，另比對 18 個 X11 擷取樣本。KCP 測試走回環，WebRTC 只測選路邏輯，未驗證公網穿透。
- **操作測試**　以兩個一般使用者容器共用封閉的回環網路，服務探索指向本機，無外部網路。每個桌面有獨立的工作目錄和顯示器，用測試替身描述登入狀態。兩端透過直接 IP 和明確核准連線。控制 1024 × 600 畫面，每場 5 次點擊、5 次按鍵，逐次驗證 10 個畫面變化及斷線後可再接收連線。此流程關閉音訊。
- **靜態畫面問題**　預設繪圖下曾發生目標端已顯示紅色、連線仍在、操控端持續黑色。測試刻意變更目標端畫面後恢復。X11 操控端在測試帳號取消「使用紋理繪製」，兩個方向各 6 場全數通過，最大座標誤差 0 像素。這可以作為暫時處理方式，仍需區分首幀送達、貼圖註冊與顯示同步的影響。沒有改程式預設值。
- **GNOME 元件**　在 24.04 上使用 Mutter 46.2、xdg-desktop-portal-gnome 46.2、1366 × 768、100% 縮放。分開測試 ScreenCast、RemoteDesktop 唯讀與 RemoteDesktop 允許控制。三組先拒絕、再允許，逐一比對三個顏色各三個位置。唯讀時 GTK 測試視窗未收到注入的按鍵或點擊。允許互動後，5 次滑鼠點擊與 5 次按鍵逐次到達，最大座標偏差 0 像素。向入口服務發出 `Session.Close` 後切換兩次顏色，觀察 1.2 秒未收到新影格，兩組 RemoteDesktop 後續輸入都被拒絕。此項測試直接使用專案的 scrap 介面。[重跑方式](../res/release/README.md) · [XDG Session](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Session.html)
- **Wayland 分享限制**　24.04 的 Sway 1.9 搭配系統的 xdg-desktop-portal-wlr 0.7.1，在無 GPU 的 Pixman 測試環境無法取得需要的擷取格式。另用隔離副本更換後端版本，仍未得到可靠影像。這項結果不能直接推論 GNOME、KDE 或實機 GPU 也會失敗。前景展示使用的 ScreenCast 和注入鍵鼠的 RemoteDesktop 是不同介面。[wlr 擷取程式碼](https://github.com/emersion/xdg-desktop-portal-wlr/blob/v0.7.1/src/screencast/screencast.c) · [ScreenCast](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html) · [RemoteDesktop](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html)

**KDE 作為被控端**　Ubuntu 24.04 的 KWin 5.27.11 擷取測試可拒絕分享，也能允許單次分享。向 PipeWire 要求串流後，即使狀態進入執行中，測試程式仍收不到第一個可比對的影格。巢狀 X11 與虛擬輸出都未通過。追查原始碼發現，擷取端需要輸出變更通知，而虛擬 EGL 路徑的 `present` 只啟動垂直同步監視器。這是待驗證的線索，還不能判定實體顯示器會有同樣問題。下表的 KWin 成績限於操控端。[KWin 5.27 擷取](https://github.com/KDE/kwin/blob/v5.27.11/src/plugins/screencast/screencastmanager.cpp) · [虛擬輸出](https://github.com/KDE/kwin/blob/v5.27.11/src/backends/virtual/virtual_egl_backend.cpp)

### KDE 6 的被控端測試

KWin 6 的畫面擷取需要 OpenGL 合成。最初在沒有 DRM 裝置的容器中使用 QPainter，無法取得影像。後來改在獨立的 QEMU 虛擬機內啟動 Debian 13、KWin 6.3.6、xdg-desktop-portal-kde 6.3.5 和 PipeWire 1.4.2。虛擬機只開回環，透過 vgem 與 Mesa llvmpipe 提供軟體 OpenGL，不接主機桌面、麥克風或實體顯示卡。這是另一套環境，無法據此判定 Ubuntu 的 KWin 5.27 問題已修復。[KWin 6 擷取原始碼](https://github.com/KDE/kwin/blob/v6.3.6/src/plugins/screencast/screencaststream.cpp) · [虛擬顯示後端](https://github.com/KDE/kwin/blob/v6.3.6/src/backends/virtual/virtual_backend.cpp)

- **元件層**　透過專案的 scrap、RemoteDesktop 與 PipeWire，每輪先在系統對話框拒絕，再允許一次，未保留授權。五次全新啟動的測試中，1366 × 768 畫面共核對 45 個色點，25 次按鍵、25 次點擊全數到達。滑鼠最大誤差 0 像素。
- **關閉後的影格**　初測曾在關閉後多讀到一幀，當時沒有記下其顏色，無法區分先前排隊的舊畫面或關閉後的新畫面。後續五輪在關閉後變換兩次顏色，增加影格分類及觀察時間。每輪都拒絕額外的按鍵請求，第一次變色後觀察 4.5 秒，沒有再讀到影格。保留初測異常紀錄，實機仍需重驗。

- **應用程式層**　另將 Ubuntu x64 預覽包放入 Debian 13 虛擬機，在兩個獨立帳號上以 X11 操控端連入 KWin 6。透過 RustDesk 確認和 KDE 單次授權後，操控端取得 1 比 1 影像，五個點位各按一次滑鼠和鍵盤，十次變色全部讀回，最大偏差 0 像素。向操控端視窗傳送標準的 `WM_DELETE_WINDOW` 後，連線終止且被控端仍處於監聽狀態。單獨傳送 Alt+F4 時，曾在 24 秒內仍未斷線，無法只靠快捷鍵判定已離線。
- **重跑時的異常**　另有一輪完成十次變色卻未收到關閉確認。測試端改用 [Xlib sync](https://github.com/python-xlib/python-xlib/blob/master/Xlib/display.py#L155-L168) 等 X 伺服器處理關窗要求，仍需另外查驗連線。之後至少兩輪確認成功，不能斷定先前失敗的根因。還有一輪在第三次按鍵與第四次點擊之間多收到一次按下事件，當時沒有放開時序，無法判定是模擬環境自動重複或傳送問題。再有兩輪停在測試用核准畫面，未進入鍵鼠測試。這些失敗沒有計入通過。
- **加嚴驗收**　測試客體只接受唯一的回環測試請求，從無障礙樹找出單一組核准和取消選項。移除與授權無關的「桌面至少四個程式」等待條件。被控視窗逐一比對「點擊、按下、放開」五次，額外或漏掉事件都失敗。其中一輪通過兩道核准，在首個點擊之前中止。另一輪明確回報找不到授權按鈕。
- **最後的重測**　一次診斷看到第二個 RustDesk 視窗的無障礙節點在核准按鈕可用前消失，無法僅從節點判定程序是否退出。改成先等主視窗，再啟動操控端。有一輪順利通過兩道核准，155 秒內仍沒有取得符合 1366 × 768 的測試色塊，沒有收到任何鍵鼠事件。這不等於畫面一定全黑。最後一輪使用隨附測試程式，主視窗及回環連線都已就緒，仍在等 RustDesk 的核准按鈕時逾時。
- **判定**　新版嚴格驗收尚未整輪通過。保留先前成功的畫面與操作紀錄，KWin 6 仍列為實驗環境。這些調整都只在隔離測試中生效。產品的授權、鍵盤或關窗邏輯維持原狀。實機應先測不含敏感內容的文字，確認長按、快速按鍵、輸入法及關閉視窗後的連線狀態。
- **限制**　準備期間曾遇到模擬環境的授權視窗尚未就緒、首幅影像太慢與等待時間不足。改用明確的視窗與色點條件，並放寬測試逾時限制。軟體模擬中取得指定尺寸畫面的等待可能長達數十秒，未變更產品逾時或繪製設定的預設值。沒有執行完整 Plasma 桌面，無法推算實機畫面速度或穩定性。

### 用完整應用程式驗證 Wayland 被控

以 Ubuntu 24.04 的巢狀 Mutter 與 GNOME 分享視窗為被控端，在前景啟動可攜版，從另一個無外網容器提出連線。分別通過 RustDesk 核准、桌面分享、允許互動後，才開始操作空白 GTK 視窗。目標端每收到左鍵或字母 k 就切換顏色，兩端獨立核對變色和輸入座標。[重跑正常及失敗案例](../res/release/README.md)

| 操控端 | 觀察結果 | 發行判讀 |
|---|---|---|
| Ubuntu 22.04、24.04 的 X11 | 各測 4 種視窗尺寸、20 次點擊與 20 次按鍵。兩版的偏差方向一致。 | 可重現視窗尺寸造成的 1 像素偏差，未修改定位演算法。 |
| Ubuntu 22.04、24.04 的 Sway | 各 5 次點擊與 5 次按鍵、10 次變色，座標最大誤差 0。 | 可在兩端原生 Wayland 的隔離環境連線及斷線。 |
| Ubuntu 24.04 KWin 5.27.11 | 連續 3 場，共 15 次點擊、15 次按鍵和 30 次變色。座標最大誤差 0。 | 巢狀 KWin，未啟動完整 Plasma。先雙擊本機標題列最大化，沒有測到首次按鍵直接送到遠端的情況。 |
| Ubuntu 24.04 GNOME Shell，先在本機空白桌面用過滑鼠 | 連續對照中 3 場均正確，共 15 次點擊及 15 次按鍵。 | 只適用於已啟用的虛擬指標。 |
| 同一個 GNOME Shell，新建後完全沒按過滑鼠 | 第一個目標為 (125, 180)，實際落到 (0, 0)，後 4 次命中。 | **未通過。** 測試能攔下只有畫面變色、座標卻錯誤的情況。 |

X11 操控端在 1366 × 768 的原始畫面上以 1 比 1 顯示。視窗 1435 × 892 時向左偏 1 像素，1434 × 891 時向上偏 1 像素，1435 × 891 時兩軸各偏 1 像素，1434 × 892 時兩軸都準確。四種尺寸共 20 個位置，兩版 Ubuntu 各重做一次。這是特定尺寸、佈景與縮放的結果。

**GNOME 首擊**　在全新的模擬環境，移動滑鼠 9 次後，測試程式仍未收到 Wayland 指標移動事件。第一次點擊後才開始收到。改成先在本機空白桌面按一下、再啟動 RustDesk，9 次移動都有送達。改連 X11 目標時也曾重現首擊座標錯誤。這將排查範圍縮小至操控端和巢狀桌面，尚不足以判斷實機原因。單獨使用 Mutter 當操控端時還曾在這個環境異常結束。完整 GNOME Shell 與僅使用 Mutter 的結果分開記錄。

**試用方式**　只用獨立帳號及沒有重要按鈕的測試畫面。連線前在操控端確認滑鼠已啟用。連線後先比對目標端游標和點擊位置，有偏移時停止測試。尚未驗證使用者的真實桌面、系統列撤權、登入畫面或多螢幕。

### Windows 和 Linux 互通到哪一步

| 測試 | 結果 | 測量範圍 |
|---|---|---|
| Windows ↔ Ubuntu 22.04 | 4 組、4,800 包全數解碼 | 兩個方向各傳單麥和混音 |
| Windows ↔ Ubuntu 24.04 | 4 組、4,800 包全數解碼 | 兩個方向各傳單麥和混音 |
| Windows ↔ Linux ARM64（QEMU） | 4 組、4,800 包全數解碼 | 一般 ARM64 建置，非 Jetson 實機。混音第二路振幅為主音的 49.71% 至 50.29% |
| Windows → Ubuntu 22.04 私有 PipeWire | 三輪 7,200 包，第二路振幅 49.73% 至 49.74% | 逐輪量測單麥、混音與本機半音量對照 |
| Windows → Ubuntu 24.04 私有 PipeWire | 三輪 7,200 包，第二路振幅 49.73% 至 49.74% | 同上，另驗證另一條路由的訊號未達干擾門檻 |
| Windows → 模擬 ARM64 解碼 → x64 私有 PipeWire | 三輪 7,200 包，第二路振幅約 49.74% | 檢查跨架構解碼與路由，沒有使用板上音效卡 |
| Linux 加密回環 → 私有 PipeWire | 兩版的第二音源振幅均為主音的 49.7% 左右 | 混音設定 50%，檢查兩組虛擬輸入互相隔離 |

前三列在同一台電腦執行兩個原生建置，用匿名管線交換加密訊息，逐包核對開啟、同意、序號、位元組和關閉。每次傳送 8 秒的合成資料，單麥 5 ms × 1,600，混音 10 ms × 800。兩個方向的主音及第二路振幅符合設定。測試用一次性隨機資料初始化通道，未重跑桌面登入或權限流程。

**從 Windows 讀回至 Linux 虛擬輸入**　再用另一批資料，將 Windows 測試程式送出的音訊交給 Ubuntu 解碼，確認通道關閉後，以匿名記憶體檔將同一段聲音送進該版本的私有 PipeWire。每次同時量測兩個虛擬輸入，另一條使用 Linux 本機產生的合成對照，振幅刻意減半。每輪分別讓 Windows 傳送單麥和混音，合計三輪、12 次程序配對。三個頻格中，指定路徑的讀回振幅與解碼後的振幅相差不超過 0.006 dB，非指定頻格的振幅最高 0.000010。這是分段量測，沒有同時傳輸桌面或測網路延遲。故意給錯檔案描述元或引數時，兩版各 7 個反向案例均被拒絕，沒有 PCM 輸出。

**ARM64 延伸驗證**　同一份合成音測試程式另編成 Linux ARM64，在 QEMU 使用者模式進行接收、解碼、播放緩衝及本機對照音的產生。接收端讀回相對於解碼的增益差小於 0.006 dB，非指定頻格最高 0.000048。PipeWire 服務在 Ubuntu 24.04 x64 執行，未測 ARM64 上的音訊驅動。與兩個 Ubuntu x64 組合計 21,600 包。這一批讀回與前述雙向交換封包分開計數。

最後一列另在兩版 Ubuntu 各走一次本機 TCP 加密回環，再把解碼結果放進記憶體檔案送到私有音訊圖，每次觀察約 6 秒。單麥用 950 Hz，混音用 1550 與 2350 Hz，另一組測試頻率在各自讀回端的振幅均低於 0.00001。舊版 PipeWire 使用記憶體內 WAV，新版用直接串流。這些測試可核對格式、振幅和路由，無法量出兩台電腦的端到端延遲。[重跑音訊測試](../res/audio-lab/README.md)

### Jetson 的歷史實機成績

以下來自先前的實機測試，用來為下一版建立比較基準。當時編譯的 ARM64 測試包沒有重新部署。不可把舊版結果當成新包成績，Windows R12 的版號也與 Jetson 的版號分開。

| 舊版實機測項 | 前測 | 0.4.1.5 後測 |
|---|---:|---:|
| Nano 固定偏移，每秒實見相異標記的平均數 | 33.10 | 44.37 |
| 固定偏移，每秒 ≤32 張的秒數 | 32／60 秒 | 0／60 秒 |
| 固定偏移，最低單秒 | 24 張 | 36 張 |
| 固定偏移，已看見的動態標記延遲 P95 | 79.08 ms | 77.59 ms |
| 固定偏移，靜止尾碼首見時間中位數 | 68.13 ms | 80.48 ms |
| Nano 桌面 H.265 編碼，平均／最低區段 | 45.38／36.90 FPS | 47.49／38.00 FPS |
| Orin NX 桌面 H.265 編碼，平均／最低區段 | 55.84／52.50 FPS | 55.95／54.30 FPS |

Nano 前測為 0.4.1.4，Orin NX 前測為 0.4.1.3。固定偏移使用 +300 μs，每版五輪各 12 秒。自然起始使用 0 或 7 ms，每版十輪各 12 秒。兩版自然起始都沒有每秒 ≤32 張的區間。這次核對了 360 列逐秒紀錄，固定偏移的最低實見張數有進步，但尾碼等待增加 12.35 ms。新版本應同時檢查動態流暢度與停下來後的最後一張。

桌面編碼資料取各五輪 1080p 動畫的完整 H.265 記錄區段，區段約五秒。它與 Windows 每個來源秒看見多少個相異標記是不同指標。舊資料不足以證明已穩定 60 FPS，也不能排除長時間才發生的掉幀。[重算逐秒紀錄](../res/release/README.md)

## 工作排程與通過條件

下列是建議的驗證順序，沒有排定自動執行或對外發布。需要實機、憑證的項目可分開推進。

本機預覽附有[可接續填寫的實機驗收表](../res/release/field-trials.html)，按三輪分成 20 個連線方向、148 個測項。選擇的左端負責操控，右端接受連線。所有欄位從「未測」開始，與上方本輪量測分開。請記錄每一組版本、作業系統、顯示協定和網路的差異，保留原始 CSV，不要填入裝置 ID、帳號或私密紀錄。若只是缺少裝置或安裝檔，選「受阻」即可。

| 階段 | 先做什麼 | 什麼時候可以往下走 |
|---|---|---|
| 本輪預覽 | Windows 音訊、Ubuntu 套件、平台分流、校驗值與回復說明 | 能追溯每個實際檔案和測試範圍。Windows 及 Ubuntu 明確標成未簽章本機預覽。 |
| 第一輪實機 | Windows A ↔ B，交替操控與被控。同步驗證 Nano、Orin NX 現有路線。 | 同一位說話者及同一音源的延遲分布、前後增益、斷音、撤權、重連與預設裝置。Jetson 以相同 1080p H.265 場景比較中位 FPS、最低 1% 與低於 35 FPS 的秒數，分開記錄溫度及時脈。 |
| 第二輪實機 | Windows ↔ Ubuntu X11，接著在 22.04、24.04 的 GNOME／KDE 進入 Wayland。 | 雙向各測連線、核准、拒絕、縮放、多螢幕、靜止首幀、休眠、斷線再連。先通過桌面與控制，再驗證 PipeWire 獨立虛擬輸入、撤權與移除。[PipeWire loopback](https://docs.pipewire.org/page_module_loopback.html) |
| 第三輪實機 | Apple Silicon 先和 Windows 互連，再測 Intel。逐項驗證麥克風、螢幕錄製、輔助使用等權限。 | 使用乾淨帳號依序拒絕、允許、撤銷再重開。兩個 CPU 各自實測之後，才評估合併 Universal 版本。 |
| 發行候選 | 從乾淨建置來源重建、簽章、驗證安裝及回復，先由小範圍試用。 | 每個上架平台均有具名測試環境、已知限制、校驗值與上一版回復指引。缺實機的平台留在測試清單。 |

### Mac 先檢查套件是否漏了某一種 CPU

Mac 的框架主檔可能與框架同名而沒有 `.dylib` 副檔名，光看主程式和動態庫檔名會漏掉它。[Apple 的套件執行檔規格](https://developer.apple.com/documentation/bundleresources/information-property-list/cfbundleexecutable)

本專案的 [Mac 打包流程](../build.py) 另會把 `service` 複製到 `Contents/MacOS/`，Xcode 專案則將 `liblibrustdesk.dylib` 嵌入 Frameworks。服務沒有獨立 plist，原先按檔名與 plist 查找會漏掉它。現已檢查兩者是否存在，並逐一核對架構。打包流程依建置主機選擇單一架構，因此現階段先規劃 Apple Silicon、Intel 兩包。只合併主程式無法提供完整的 Universal 支援。

這次用實際編譯的兩種音訊物件，透過 LLVM 在隔離環境檢查模擬套件內的主檔、service、框架、核心動態庫、XPC、內嵌 App、App Extension、外掛與可載入的 bundle。9 處都有雙架構時通過，再逐一把其中一處換成單架構，9 次都能找出缺漏。這能確認發行檢查會攔下這類包裝錯誤，沒有把測試檔當成可執行程式。真正的連結、載入、簽章及服務授權要在 Mac 上驗收。[重跑步驟](../res/release/README.md)

### Mac 的兩條音訊路徑

1. **Mac 作為操控端**　先讓用戶選定單一麥克風。專案已有麥克風用途字串和 audio-input 權限。若實作指定 App 音訊，可另用 macOS 14.2 以上的 Core Audio taps。當前原始 Info.plist 缺少 `NSAudioCaptureUsageDescription`，在功能接上之前不宣稱支援，也不預先增加權限要求。[Apple 的程序音訊擷取範例](https://developer.apple.com/documentation/coreaudio/capturing-system-audio-with-core-audio-taps) · [用途說明](https://developer.apple.com/documentation/bundleresources/information-property-list/nsaudiocaptureusagedescription)
2. **Mac 作為被控端**　另做 Core Audio 虛擬輸入原型，先用合成訊號驗證單麥和混音隔離，檢查重啟及移除後的預設裝置。再把加密通道接入並量實際延遲。[音訊伺服器外掛](https://developer.apple.com/documentation/coreaudio/creating-an-audio-server-driver-plug-in) · [Apple Silicon 與 Intel](https://developer.apple.com/documentation/apple-silicon/building-a-universal-macos-binary) · [macOS 公證](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution)

## Release 如何避免下載錯檔

**先選安裝用途，再列平台和架構。** 可安裝的檔案和驗證紀錄放在不同區塊。核心函式庫、編譯物件及未簽署的核心驅動都不放進一般下載區。

| 使用者要做的事 | 檔案／顯示方式 | 規則 |
|---|---|---|
| 更新既有 Windows x64 | `rustdesk-nexus-2.0.0-windows-x64-update.exe` | 需已有 x64 Flutter 安裝與服務。會備份並重啟服務。[校驗與回復](../res/windows-mic-update/README.zh-TW.md) |
| Windows 第一次安裝 | 獨立的完整安裝程式 | 尚未提供。更新程式不取代首次安裝。 |
| Android 操控端 | `rustdesk-nexus-2.0.0-android-arm64.apk` | ARM64 側載預覽版，開發簽章。詳見 [Android 測試紀錄](android-microphone.zh-TW.md)。 |
| 試用 Ubuntu x64 | `rustdesk-nexus-2.0.0-ubuntu-x64.tar.xz` | 可攜式目錄。標示測過的 Ubuntu 版本、顯示系統、靜止黑畫面與指標偏移。 |
| Jetson Nano／Orin NX | `rustdesk-nexus-2.0.0-jetson-arm64.deb` | 2.0.0 起在檔名標明 Jetson。預覽包要過板端檢查，不能以一般 ARM64 代用。 |
| macOS、一般 ARM64、虛擬驅動 | 只列進度和已知限制 | 通過各自的發行條件再提供下載。 |

用 [發行檢查工具](../res/release/README.md) 的 `--notes` 參數可以在本機產生繁體中文版的 Release 草稿。歷史草稿只涵蓋部分套件。更新版本時先審查新的檔名、途徑、校驗值和已知限制，再更新草稿。

### 版本與發行線

各平台共用根目錄 [VERSION](../VERSION) 的三段式版本，從 2.0.0 起算。修正問題升至 2.0.1，新增相容功能升至 2.1.0，不相容變更升至 3.0.0。Windows .82、Android .81 與 Jetson 0.4.1 系列保留原標籤、檔名及校驗值。

Flutter 的 `pubspec.yaml` 同步設定產品版本，`+` 後的數字是建置序號，與產品版本分開。ARM64 分架構 APK 需可從原版號 2081 升級。Windows 更新器的檔案版本採四欄 `2.0.0.0`，對外顯示 `2.0.0`。Rust 核心的 `Cargo.toml` 版本保留 1.5.5，供上游相容性與連線協商使用。

- [Flutter 標籤工作流](../.github/workflows/flutter-tag.yml) 維持原本的觸發條件。[發布步驟](../.github/actions/nexus-release/action.yml) 只調整對外名稱與說明。上游更新中繼資料的來源限制照舊。
- [Jetson 打包腳本](../jetson/scripts/build-deb.sh) 會分別核對 Nexus 版本及 RustDesk 上游底包版本。歷史測試版次為 `1.5.5-jetson.0.4.1.6`。
- **歷史 R12 原始套件的限制**　已檢查 Windows 更新程式本體、內部 91 個檔案和 Ubuntu 92 個檔案。Windows 的 `app.so`、`flutter_gpu_texture_renderer_plugin.dll` 及 `librustdesk.dll` 有專案來源目錄，另兩個外掛帶有其他 Windows 建置環境的使用者路徑。Ubuntu 本輪未命中相同檢查。發行前使用乾淨的通用建置位置，逐項處理 Rust、Flutter 及原生外掛的路徑，重建後再測。已測的 R12 及其校驗值維持原樣。[重跑掃描與連結器測試](../res/release/README.md)
- 公開發行前固定原始碼提交、子模組版本、工具鏈、依賴清單和對應原始碼，核對授權與第三方聲明。每個檔案保留獨立 SHA-256 及簽署資訊。雜湊可確認檔案相同，不能替代發行者身分驗證。
- 歷史版本中，相同的 1.5.5 顯示版本可以包含不同實驗內容。成為公開候選版前，檔名和 About 都應有可區分的建置識別，避免重用舊版連結、破壞回復或覆寫已發布檔案。
