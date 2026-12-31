# RustDesk Nexus 手機麥克風與輸入提示

RustDesk Nexus 是基於 RustDesk 的非官方社群分支。

## 從 Android 傳送聲音到 Windows

1. 在受控的 Windows 電腦安裝相容的 Nexus 版本及虛擬音訊裝置。在 RustDesk 安全設定開啟「允許麥克風直通」，並允許此連線使用音訊。
2. 在 Android 使用 RustDesk ID 建立有加密的遠端桌面連線。直接輸入未加密的 IP 位址時，不會提供直通功能。
3. 等第一張畫面出現後，點下方工具列的麥克風並同意 Android 錄音權限。顯示紅色代表已開始傳送。Windows 接收程式須選對錄音裝置，才會聽到這條音訊。
4. 使用 VB-CABLE 時，在 Windows 的會議、聽寫或錄音軟體選擇 `CABLE Output (VB-Audio Virtual Cable)` 當麥克風。保留原本的系統預設喇叭。若接收端已安裝並啟用專用驅動，單一麥克風請改選 `RustDesk Microphone`。
5. 再點一次麥克風即可停止。收合工具列後，仍可點畫面上的紅色麥克風停止傳送。切到背景、離開桌面或對端撤銷許可時會停止，回到前景須手動再開。

這個版本使用 Android 系統選定的錄音來源，僅支援單一來源。語音通話和麥克風直通互斥。避免把 Windows 桌面音訊來源設為直通使用的錄音端點。若另一條連線已占用虛擬線路，請先從那條連線停止直通。

## Windows 內建手機輸入狀態

在已啟用 iPhone 聊天輸入的 Windows 電腦，右鍵點 RustDesk 原本的系統匣圖示，在「開啟」下方可看到目前的手機輸入狀態。點選該列可預覽提示。原本的 `/輸入`、`/連續` 及 `/聊天` 指令仍適用。

此列反映 iPhone 文字輸入模式。Android 音訊傳送狀態顯示在手機的連線工具列。這次沒有擴充 iOS 或 Web 的麥克風能力。

Windows 更新程式 1.5.5.80 會在安裝後驗證整合功能，對於已識別的舊提示工具才移轉其啟動捷徑。請以一般使用者雙擊程式，待 Windows 提示再確認權限。詳見[更新及回復說明](../res/windows-mic-update/README.zh-TW.md)。

## Android 建置範圍

在現有 Android 建置流程加入 Gradle 專案屬性 `nexusMobile=true`，或設定環境變數 `ORG_GRADLE_PROJECT_nexusMobile=true`。此選項使用獨立套件名 `org.rustdesknexus.mobile` 及 Android API 23 以上。既有 Android 命名空間及 JNI 入口保持原樣。未傳入屬性時保留原套件名與最低版本。

使用專案指定的 Flutter SDK、既有橋接檔、ARM64 Android 原生核心及對應的 `libc++_shared.so`。本機測試用 APK 僅供 ARM64 裝置側載，採開發簽章。正式發行前須使用自己的發行金鑰，升級已裝的 APK 須保持相同簽章。

本次側載版標示為 1.5.5.80。Android 顯示的版本名稱是 1.5.5，分架構建置後 ARM64 的版本碼是 2080。套件與官方版可並存，各自保留 ID 與設定。

## 2026-12-31 安裝版 Windows 實機複測

Windows 由 1.5.5.79 更新至 1.5.5.80。兩台 Android 透過本機迴環、ADB 轉送與暫時的測試 ID 伺服器，分別以加密連線進入已安裝的 Windows 服務並操作真實桌面。測試期間停用公開註冊。

以 Android 系統回報計算收音時間。Windows 從 VB-CABLE 的 CABLE Output 每 250 ms 統計一次訊號，僅保留數值。以下是第二輪各自啟停的結果。啟用前各有 5 個區間全靜音，關閉後的統計從點按約 1.1 秒後開始。

| 裝置 | 收音時間 | 啟用時有訊號的區間 | 關閉後靜音的區間 |
| --- | ---: | ---: | ---: |
| Redmi Note 10 5G | 5.268 秒 | 12/12 | 31/31 |
| 三星 SM-T220 | 6.687 秒 | 15/15 | 36/36 |

兩台啟用時都顯示紅色麥克風，停止後紅色消失，Android 結束收音，Windows 釋放虛擬音訊端點。第一輪兩台在關閉後各有一個區間出現非零訊號，來源未確定。兩台都關閉的 12 秒基準檢查全程靜音，第二輪未重現。這項測量未涵蓋端到端延遲、音質或外網表現。

雙機同時要求直通時，Android 只回報先啟用的手機正在收音。手機停止後，測試工具把平板的警示色誤判為啟用，再點了一次，平板短暫收音約 4 ms 後即由保護流程關閉。未確認完整交接。

Windows 更新後已核對單一系統匣程序、載入的新版核心、輸入提示接收視窗與舊版捷徑移轉。未目視核對安裝版的右鍵選單，也未使用實體 iPhone。已還原原本的 ID 伺服器，核對 ID 與六項音訊預設角色均未改變。兩台 Android 的測試版、輔助套件與測試轉送均已移除。

## 2026-12-30 實機結果

Redmi Note 10 5G（Android 13）和三星 SM-T220（Android 14）透過無線 ADB 安裝。兩台裝置的已安裝 APK 均與建置成品 SHA-256 一致。測試後已移除測試設定、臨時測試套件與連接埠轉送，兩台的單次錄音授權都已失效。

Android 端使用完整 APK，從連線工具列啟用麥克風，選擇「僅允許這一次」。Windows 端用本工作樹的接收和播放程式碼，在隔離測試程式內完成 RustDesk 加密握手，傳送合成桌面並用真實 VB-CABLE 測試。採用 48 kHz 單聲道 Opus、5 ms 音框。Windows 另從 CABLE Output 讀取訊號強度。只記錄數值，不保留錄音。停用公開註冊，連線透過本機迴環和 ADB 轉送。本輪沒有使用公開伺服器、第三方會議軟體或安裝中的 Windows 服務作為測試接收端。

| 測試 | 收到的音訊封包 | 序號缺口 | 觀察 |
| --- | ---: | ---: | --- |
| 三星單獨啟停 | 528 | 0 | CABLE Output 峰值 3.91% 滿刻度 |
| Redmi 單獨啟停 | 560 | 0 | CABLE Output 峰值 1.30% 滿刻度 |
| 三星收合工具列並從浮動按鈕停止 | 1,390 | 2 | Redmi 同時申請時收到忙碌 |
| Windows 撤銷 Redmi 的許可 | 534 | 0 | 錄音停止，重新申請被拒，沒有再開麥克風 |
| 三星切到背景 | 660 | 0 | 自動停收，回到前景沒有自動開啟 |
| 三星連線中斷 | 496 | 0 | Android 回報錄音已結束 |
| 再次交叉測試，三星、Redmi、三星依序先開 | 1,123、836、828 | 1、0、0 | 三次第二台都收到忙碌，原串流仍有訊號 |

真實線路九輪共收到 6,955 個音訊封包，另有三個序號缺口，都在三星交叉測試出現。兩次缺口分別相當於 10 ms 和 5 ms 的編碼資料。這個計數無法單獨判斷成因或可聽到的中斷長度。停止後仍可能有少量在途封包，接收端停止接受該串流。

另外以純記憶體接收端進行兩輪單機和兩輪交叉測試，共解碼 3,412 幀，無序號缺口、無格式或解碼拒絕。四輪均有非零訊號。上述峰值受現場音量影響，不能用來比較兩支麥克風的增益或音質。尚未量測口到耳延遲。

測試前 CABLE Output 已是 Windows 的一般及多媒體預設錄音裝置，與早期安裝 VB-CABLE 前的備份不同。測試前後六項音訊預設角色完全相同。未更動使用者當下選擇的預設裝置。

Windows 隔離測試驗證了五個輸入模式的選單文字、原生提示視窗、預覽、重設與停用。這項檢查不代表已安裝更新，亦未使用實體 iPhone 進行測試。

## 修改範圍

| 路徑 | 用途 |
| --- | --- |
| `flutter/android/app/build.gradle`、`MainActivity.kt` | 提供獨立安裝選項，處理前景錄音授權與拒絕。 |
| `flutter/lib/mobile`、`flutter/lib/models`、`flutter/test/android_microphone_button_test.dart` | 顯示麥克風狀態，離開連線或切換到背景時停止，測試開關和權限。 |
| `libs/base/src/mic_audio*`、`libs/base/Cargo.toml`、`Cargo.lock`、`libs/scrap/src/android/ffi.rs` | 在專用執行緒使用 Android AudioRecord，透過現有的 Java VM 和應用程式環境存取錄音裝置。 |
| `src/client.rs`、`src/client/io_loop.rs`、`src/microphone*`、`src/lib.rs`、`src/flutter*.rs`、`src/ui_session_interface.rs` | 在 Android 連線重用既有加密通道、Opus 音訊和遠端撤權流程。 |
| `src/tray.rs`、`src/tray/ios_input.rs`、`src/server/connection/ios_chat_input.rs` | 在既有 Windows 系統匣選單顯示文字輸入模式，只傳遞狀態碼。 |
| `res/windows-mic-update` | 建置 Windows 更新程式，核對舊版提示工具及備份啟動捷徑，測試移轉與回復。 |
