# RustDesk Nexus · Windows 麥克風直通

基於 [RustDesk](https://github.com/rustdesk/rustdesk) 的非官方社群分支。

控制端 A 使用自己的麥克風，讓目標電腦 B 的會議軟體、瀏覽器或錄音程式收到輸入。本版支援兩端皆為 Windows x64 的 RustDesk Flutter 桌面版。B 使用獨立的 VB-CABLE 虛擬音訊裝置。RustDesk 內建開關，沒有內建核心驅動。

## 本次音訊更新

[Windows 雙擊更新步驟](../res/windows-mic-update/README.zh-TW.md) · [設計與量測結果](audio-transport.zh-TW.md) · [專用驅動開發狀態](../res/windows-audio-driver/README.zh-TW.md)

兩端都更新可協商短封包。操控端的 **▾ → 混合另一個音源** 可選第二支實體麥克風或一個正在播放的應用程式，調整第二音源音量並明確按「開始傳送混音」。收音包含該程式和子程序，瀏覽器可能同時包含多個分頁。停止後第二音源會清空。B 仍選 `CABLE Output`。專用驅動已能建置，但未取得正式簽章，更新程式不會安裝它。

## 如何使用

1. 兩端都用支援此功能的版本。如有安裝服務，請確認實際接受連線的服務也是新版。只換控制端或只開新版介面，舊版服務不會提供直通。
2. 在 B 安裝 [VB-Audio 官方 VB-CABLE](https://vb-audio.com/Cable/)，依官方提示重新啟動。保留原本的預設喇叭和麥克風。應用程式需能指定自己的麥克風，且具備 Windows 的麥克風權限。
3. 在 B 的 RustDesk 開啟「設定 → 安全 → 權限」，按需要解鎖安全設定。確認「啟用音訊」已開，另勾選「允許麥克風直通」。此權限預設關閉，即使選了完全存取也要另行允許。若先前已連線且改過音訊權限，請重新連線。
4. 在 B 的**會議或錄音程式**選取 `CABLE Output (VB-Audio Virtual Cable)` 作為麥克風。RustDesk 會將聲音寫入配對的 `CABLE Input`。請勿把這條線設為 Windows 預設喇叭，或設為 B 的 RustDesk 音訊來源，否則會拒絕傳送以防回送。
5. 從 A 建立**加密的遠端桌面連線**。按工具列麥克風旁的 **▾**，選「系統預設」或指定一支本機麥克風。再按麥克風圖示才會傳送。沙漏代表等待，紅色麥克風代表正在傳送。滑鼠停在紅色圖示上或按旁邊的 **▾**，可看到實際開啟的裝置名稱。再按一次麥克風即可停止，等待中也可取消。斷線後不會自動重開。
6. 視訊會議建議配戴耳機。關閉後虛擬裝置仍留在 Windows 中，RustDesk 會停止送音，不會移除裝置或改動預設值。

若工具列沒有按鈕，請先核對雙方版本、連線類型與加密狀態。這個分支的純 IP 直連不會協商此功能。若顯示忙碌，請先結束語音通話或另一個直通工作階段。裝置更換後請關閉再開啟，系統不會自動切換來源。

### 在操控端選麥克風

- 選擇只存在 A 的 RustDesk 本機偏好設定，其他連線下次開啟直通時也會使用此偏好。選擇本身不會開始收音，不會改 Windows 預設裝置、桌面聲音或語音對講設定。B 仍在應用程式選用 `CABLE Output`。裝置名稱與選擇值不放進直通封包。
- 「系統預設」會在每次開始收音時重新查詢 Windows 預設輸入。指定裝置則依端點識別值比對，改變預設裝置或清單順序不會改變選擇。要換裝置，先停止傳送，選好再開啟。插拔後請重新打開選單刷新清單。
- 指定裝置已移除、停用或無法開啟時，直通會失敗，不會自動選另一支。驅動重裝或更換 USB 埠可能需要重新選擇。若兩支麥克風的 Windows 完整顯示名稱完全相同，目前的音訊函式庫無法安全區分，請先在 Windows 將兩支**實體**麥克風命名為不同名稱。請保留 VB-CABLE 端點原名。
- 選單只讀取 Windows 的裝置屬性。實際音訊格式和存取權限會在啟動時檢查。只需選擇主要麥克風時，先前已支援直通的 B 仍可使用。新版低延遲與完整混音測試都以兩端更新為準。

### 前一版的裝置選單修改與驗證紀錄

| 路徑 | 此版變更 |
| --- | --- |
| `flutter/lib/desktop/widgets/remote_toolbar.dart`、`flutter/lib/models/microphone_redirection.dart`、`flutter/lib/models/model.dart` | 重新載入麥克風選單、顯示中英文狀態及實際開啟的來源。 |
| `libs/base/src/config/keys.rs`、`src/ui_session_interface.rs`、`src/flutter_ffi.rs`、`src/flutter.rs` | 在本機保留偏好，按下按鈕時固定本次選擇，從既有 Flutter 介面取得裝置清單和狀態。 |
| `src/client.rs`、`src/client/io_loop.rs`、`src/microphone.rs`、`src/microphone/audio.rs` | 比對裝置、拒絕錯誤替代來源、回報實際名稱。沿用直通協定，沒有將來源選擇交給對端。 |
| `flutter/test/microphone_redirection_test.dart`、上述 Rust 模組的測試 | 驗證選擇、停止、權限、排序、拔除、同名和過期事件。 |
| `res/windows-mic-update/build.py`、`res/windows-mic-update/README.zh-TW.md` | 為選單版使用不同檔名，核對壓縮檔校驗值與介面及核心功能，說明安裝方式。 |

選單版已通過 44 項 Flutter 測試、24 項 Rust 回歸測試與 1 項 Windows 裝置列舉測試。這台電腦只有 1 支符合條件的輸入，能辨認為系統預設。多支實體麥克風的切換、使用中拔除及雙機延遲仍須實測。本次沒有開啟實體麥克風，也未更新現有服務。安裝包與上版檔案清單相同，91 個檔案中只有 `librustdesk.dll` 和 `data/app.so` 內容改變。

### 安裝後請檢查預設裝置

安裝 VB-CABLE 時 Windows 可能自動切換預設喇叭。請檢查一般、媒體及通訊用途的播放和錄音裝置。這個版本開啟直通時會檢查 VB-CABLE 的兩個播放端點。如果已經有程式在使用其中之一，會回報忙碌。讀取錄音端 `CABLE Output` 的會議程式仍可正常使用。

若安裝途中已有 RustDesk 連線，既有的桌面聲音擷取可能仍綁定先前的虛擬喇叭。還原預設喇叭後，先在控制端暫時停用該連線的音訊，再恢復音訊，讓既有工作階段重新選擇裝置。若仍顯示忙碌，請確認其他程式沒有使用 `CABLE Input` 或 `CABLE In 16ch` 作為喇叭。

## 既有音訊與新增路徑

| 路徑 | 傳送方式 | 收音端 |
| --- | --- | --- |
| 桌面聲音 B → A | `src/server/audio_service.rs` 在 Windows 預設用 CPAL 取得 WASAPI 喇叭回送，指定輸入時改用該裝置。以 `Misc.AudioFormat` 告知取樣率與聲道，再傳 Opus `AudioFrame`。 | `src/client.rs` 的 `AudioHandler` 解碼並播放到預設輸出。 |
| 語音對講 A ↔ B | `src/client/io_loop.rs` 請求、等待同意、訂閱本機音訊服務。`src/server/connection.rs` 切換共用音訊來源並處理對講。 | 供雙方聆聽，播放到喇叭，無法直接當成 B 應用程式的麥克風。 |
| 麥克風直通 A → B | `src/microphone.rs` 和 `src/microphone/audio.rs` 獨立處理收音、Opus 與虛擬輸出。復用 RustDesk 已加密的連線，不另開網路連接埠。 | B 預設只寫入驗證過的 VB-CABLE。實驗驅動需另行啟用。應用程式讀取配對的錄音端點。 |

- 在 `libs/base/protos/message.proto` 加入能力欄位與獨立的 `Microphone` 訊息。收到同一串流的 `READY` 後 A 才開啟麥克風。過期的回覆不會重開錄音。沒有變動共用的 `libs/hbb_common` 版本。
- A 使用指定或預設麥克風，支援 44.1 或 48 kHz、單或雙聲道。轉成 48 kHz 單聲道，以 Opus LowDelay 傳送。雙方協商且裝置允許時每包 5 ms，混音與相容路徑為 10 ms。B 檢查封包長度、聲道、樣本數及序號，再視裝置需要重採樣。佇列有上限，短暫缺資料時會嘗試補音，持續缺資料會淡出至靜音。實際延遲仍取決於裝置與網路。
- B 需要已授權的加密桌面工作階段、音訊權限與本機明確允許。撤銷權限或中斷連線會停止寫入。直通與同一連線的語音通話互斥。每個 RustDesk 服務程序只允許一條直通串流。此限制無法隔離其他本機程式，能存取同一條虛擬線的程式也可能收到音訊。
- 裝置名稱重複、第三方改名、格式不支援或裝置不存在時會停止，不會退回實體喇叭。控制端會排除已知虛擬音源及混音器。裝置辨識依賴 Windows 端點屬性，並非硬體身分認證。
- 設定與事件沿用既有 Flutter bridge。Web 沒有直通實作。如要支援 Web 控制端，需另行實作瀏覽器收音、使用者授權與獨立 JS 用戶端的協議。此版不會開啟 Jetson、行動版或其他平台的麥克風。

## 同類產品與設計取捨

- Microsoft RDP 讓用戶端獨立控制本機麥克風輸入，先交換能力再送資料。本版沿用這個方向，採固定 Opus 格式。[音訊輸入協定](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpeai/f7ddb98c-85c4-4a57-8fee-baa4e8d56cf2) · [RDP 連線屬性](https://learn.microsoft.com/en-us/windows-server/remote/remote-desktop-services/clients/rdp-files)
- Splashtop 使用工作階段工具列、虛擬音訊裝置與單一使用者限制。本版也在工具列顯示狀態，讓使用者能隨時停止。[Splashtop 麥克風直通](https://support-splashtopbusiness.splashtop.com/hc/en-us/articles/360055835272-Microphone-Passthrough)
- Parsec 支援兩端選擇及 Windows 虛擬麥克風。本版採兩端明確同意，重新連線時需重新開啟。[Parsec 麥克風設定](https://support.parsec.app/hc/en-us/articles/32380350695956-Use-your-Microphone-with-Parsec)
- 第一階段使用獨立安裝的 VB-CABLE，未將第三方驅動放進發行包。另有專用驅動開發包，已完成建置、端點定義和可攜式測試，正式簽章、安裝／移除與實機驗證仍待完成。[VB-Audio 授權](https://vb-audio.com/Services/licensing.htm) · [Microsoft SysVAD](https://github.com/microsoft/Windows-driver-samples/tree/main/audio/sysvad) · [驅動簽署](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/driver-signing)

## 回歸測試

使用已準備好 Windows 建置環境、相符 Flutter bridge 與原生依賴的工作目錄。所有協議測試使用本機回環，沒有啟動公網註冊。預設測試不會打開實體麥克風。

```powershell
cargo test --locked --release --features hwcodec,vram,flutter --lib -- microphone audio_resampler client::audio_playback server::audio_service server::connection::test::session_scope_ server::connection::test::login_scope_latches_session_scope --test-threads=1
Push-Location flutter
flutter test test/microphone_redirection_test.dart
Pop-Location
```

有閒置且非預設的 VB-CABLE 時，可以另跑下列兩項硬體測試。第一項檢查既有播放串流能阻止直通。第二項會透過加密回環傳送 950 Hz 與 1550 Hz，檢查第二個連線被拒、錄音端頻率順序及停止後的靜音。若 Windows 將虛擬線設為預設裝置或有別的程式占用，合成音測試會中止。

```powershell
cargo test --locked --release --features hwcodec,vram,flutter --lib -- microphone::audio::tests::vb_cable_ --ignored --nocapture --test-threads=1
```

實體麥克風測試需要使用者同意。在隔離的本機環境確認 VB-CABLE 沒有其他讀寫程式後，才可單獨執行。此測試會開啟 Windows 預設麥克風約三秒，透過加密回環將聲音送到本機 VB-CABLE，只輸出封包數、峰值及停止後的靜音檢查結果，不儲存錄音。執行時可對麥克風說話或拍手。沒有可辨識訊號時，測試會回報失敗。

```powershell
try {
    $env:RUSTDESK_TEST_LIVE_MIC = '1'
    cargo test --locked --release --features hwcodec,vram,flutter --lib -- microphone::audio::tests::live_microphone_to_cable --ignored --nocapture --test-threads=1
} finally {
    Remove-Item Env:RUSTDESK_TEST_LIVE_MIC -ErrorAction SilentlyContinue
}
```

本機實測不涵蓋跨主機登入、第三方會議程式、現場回音或跨網路延遲。雙機驗收時應另確認上述項目及重新連線後直通維持關閉。

## 前一版的音量與延遲測試

最新版請看[五輪對照、長時間音量和受控網路測試](audio-transport.zh-TW.md)。

先分清楚三段時間。從按下按鈕到第一個有效音訊是啟動時間，從麥克風收到聲音到 B 的 CABLE Output 收到同一個聲音是傳輸延遲，從說完一句話到 Codex 顯示文字還包含語音辨識時間。單看紅色圖示、封包長度或網路來回時間都無法推算完整延遲。

### 離線基準

用專案的重採樣器、低延遲 Opus 編碼器和接收端解碼器逐包處理合成訊號。以已知同步訊號做互相關對齊，再比較輸入與輸出。每包立刻取出，不模擬播放時鐘或排隊，沒有開啟音訊裝置。以下為本次測量值，單一測試音不能代表所有語音頻段。

| 輸入 → 輸出 | 997 Hz 固定音 60 秒的平均音量差 | 尾端 5 秒相對開頭 5 秒的音量漂移 | 2 秒漸弱各 100 ms 的最大絕對誤差 |
| --- | ---: | ---: | ---: |
| 48 → 48 kHz | +0.018 dB | 小於 0.001 dB | 0.066 dB |
| 44.1 → 48 kHz | −0.013 dB | 小於 0.001 dB | 0.083 dB |
| 48 → 44.1 kHz | +0.005 dB | 小於 0.001 dB | 0.053 dB |
| 44.1 → 44.1 kHz | −0.025 dB | 小於 0.001 dB | 0.096 dB |

固定音為 −18 dBFS RMS，四組測試各 6,000 個 10 ms 時段，沒有時段比輸入低超過 20 dB。另測每 2 秒一級的 −12、−24、−36、−48、−60、−72 dBFS 和從 −12 降至 −60 dBFS 的連續漸弱。離線訊號偏移約 2.5 ms，未包含收集完整一包的等待、音效卡、網路、播放排程、VB-CABLE 或辨識軟體。

### 雙機實測建議

1. **驗證選擇**　在 A 接上兩支麥克風，Windows 預設設為其中一支，RustDesk 指定另一支。先確認圖示提示正確，再分別輕敲兩支麥克風附近，對照 B 的音量變化。停止後拔掉指定裝置，重新啟動應提示無法使用。先前已指定的來源不應改為預設。切回「系統預設」後再測一次。
2. **衰減與斷音**　在使用者允許的測試時段，以固定位置和音量播放已知短音與逐漸變小的語音，A 在編碼前、B 在虛擬錄音端各量 100 ms 的均方根音量與峰值。只留統計值。對齊後計算 B 減 A 的音量差，檢查開頭、結尾及長時間漂移。A 也變小時要先檢查收音距離、自動增益和降噪。A 穩定且 B 短暫歸零時再查網路與播放緩衝。另檢查左右聲道，只有一邊有音時，平均成單聲道會降低約 6 dB。
3. **單向延遲**　在 A 的收音端和 B 的 CABLE Output 偵測同一組短促測試音。兩台電腦使用已校準的共同時間基準，量測前後都要確認時鐘偏差和誤差範圍。若時鐘無法校準，可在同一台電腦先跑本機回環作對照，不報跨機單向毫秒數。閒置畫面與持續更新畫面各測至少 30 次，分開報告中位數、95 百分位、最大值及漏掉的次數。
4. **語音輸入體驗**　各唸 10 次相同的短句，包含停頓、輕聲句尾和數字。比較直通及本機直接收音的結果，獨立記錄首尾漏字次數與說完到顯示文字的時間。測試後停止直通，確認 B 不再收到新音訊，Windows 預設裝置與測試前一致。
