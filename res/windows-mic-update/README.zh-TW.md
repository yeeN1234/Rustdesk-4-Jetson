# RustDesk Nexus 麥克風直通與混音更新程式

RustDesk Nexus 是基於 RustDesk 的非官方社群分支。這份離線更新適用於已有 Windows x64 Flutter 安裝版、已註冊 RustDesk 服務的電腦。這是本機開發版，未使用程式碼簽章。請確認檔案來源並核對校驗值。

## RustDesk Nexus 2.0.0

下載 `rustdesk-nexus-2.0.0-windows-x64-update.exe` 後，先核對同一頁的 SHA256SUMS。這是既有 Windows x64 Flutter 安裝的更新程式。請在可操作本機桌面時執行，核對 UAC 提示後再確認。更新會備份舊程式、保留 ID 和設定並重啟服務，現有連線會短暫中斷。麥克風直通須另外安裝相容的虛擬音訊裝置。

建置需安裝 Python 的 `pefile`。請指定重新編譯的核心及完整 Flutter ZIP，並分別提供審查過的 SHA-256。ZIP 沿用 R12 的 91 個相對路徑與顯示驅動支援 DLL。更新程式會核對新介面、核心、桌面程式版本及專案根目錄的 `VERSION`。對外版本為 `2.0.0`，更新程式的 Windows 檔案版本為 `2.0.0.0`。防降版檢查採桌面執行檔的實際版本。輸出目錄為 `build/RustDesk-Nexus-2.0.0/windows/`。

```powershell
python -B res/windows-mic-update/build_mobile.py --dll $ReleaseDll --sha256 $ReviewedSha256 --bundle $Bundle --bundle-sha256 $BundleSha256 --test-only
python -B res/windows-mic-update/build_mobile.py --dll $ReleaseDll --sha256 $ReviewedSha256 --bundle $Bundle --bundle-sha256 $BundleSha256
```

### 2.0.0 的 Windows 建置環境

使用獨立的通用工作目錄及套件快取。Rust 的 `--remap-path-prefix` 涵蓋來源及使用者目錄，連結器用 `/PDBALTPATH:%_PDB%`。建置前只在獨立快取的 `flutter_custom_cursor/windows/flutter_custom_cursor_plugin.cpp` 將載入固定範例路徑 `mouse.png` 的 `::LoadCursorFromFileA(...)` 改為 `::LoadCursor(nullptr, IDC_ARROW)`，使用系統箭頭。保留其餘游標處理。請先重新編譯，再掃描封裝內各檔案。不可直接改寫 Flutter AOT 內容或已簽署的顯示支援 DLL。

## 歷史版本 R12

兩台電腦使用同一個 `rustdesk-nexus-1.5.5-r12-windows-x64-audio-update.exe`。只更新一端時，舊版不會協商 5 ms 音訊。這份更新不含驅動，不會把 VB-CABLE 改名，也不會更改 Windows 預設裝置。

舊檔 `RustDesk-Audio-Update-1.5.5-r12-x64.exe` 與新版更新程式內含同一份已驗證的 r12 程式。更新程式的標題及檔名已更名，請按各自的校驗檔核對。原本的客戶端仍可能顯示 RustDesk，已完成 r12 更新的電腦不需要為了更名再安裝。

- 單支麥克風可從操控端工具列的 **▾** 選「系統預設」或指定本機裝置，再按麥克風圖示開始。
- 混音可在 **▾ → 混合另一個音源** 選第二支麥克風或一個正在播放的程式，調整第二音源音量，再按「開始傳送混音」。程式擷取包含子程序，網頁瀏覽器可能把多個分頁歸在同一程序。請只選擇可分享的內容。
- 滑鼠停在紅色麥克風上可確認使用中的來源。按紅色圖示停止。停止或重連後不會自動恢復混音。單麥偏好留在操控端。
- 兩個模式在接收端都選 `CABLE Output`。暫時不要安裝未簽章的實驗驅動。詳見[音訊測試與使用說明](../../docs/audio-transport.zh-TW.md)。

## 更新兩台電腦

1. 請先結束重要操作及檔案傳輸。更新服務時會中斷這台電腦的 RustDesk 連線。如果目前透過 RustDesk 操作另一台電腦，先更新被控端，等它恢復後再更新控制端。
2. 在每台電腦上雙擊更新檔，確認 Windows 的系統管理員提示。倒數五秒內可取消。倒數結束後會自動停止原服務、關閉對應安裝路徑下的 RustDesk、備份、更新，再啟動原服務。更新期間不要關機。
3. 顯示「更新完成」表示服務和被控端已通過檢查。若所有檔案與日期一致且原服務正在執行，程式會檢查健康狀態並顯示「已是這個版本」，不重複停機。一般雙擊會由原使用者重新開啟主程式。若直接以管理員執行，可從原捷徑開啟。
4. 兩端仍可能顯示相同的 1.5.5 版本號。請確認操控端的麥克風下拉選單出現「混合另一個音源」，被控端有「設定 → 安全 → 權限 → 允許麥克風直通」，並核對原本的 ID 和連線設定。

接收聲音的電腦需另裝 [官方 VB-CABLE](https://vb-audio.com/Cable/)，本檔不會安裝驅動或切換預設音訊裝置。若兩端要互換方向，兩台都需要驅動。接收端開啟「啟用音訊」與「允許麥克風直通」，在會議程式指定 CABLE Output 作為麥克風。透過支援加密的 RustDesk ID 連線，在控制端工具列按麥克風啟用，再按一次關閉。純 IP 直連不提供此功能。

## 備份與失敗處理

- 每台電腦的備份各自放在安裝目錄下的 `RustDesk-Backup-日期時間-隨機碼`，預設安裝目錄為 `C:\Program Files\RustDesk`。備份僅限系統管理員及 SYSTEM 讀取，可能包含敏感資料。請勿傳給別人或複製到另一台電腦。
- `app` 保存套件所對應的原有程式檔，`config` 保存已找到的本機服務和使用者設定，`backup.txt` 記錄檔案校驗及設定來源。套件不含個人 ID、設定或備份。更新不解除安裝，不匯入、編輯或重設原始設定，不覆寫驅動和套件以外的元件。
- 進入更新後若發生可攔截的錯誤，程式會嘗試回復被替換的檔案、移除新增的套件檔案、還原建置日期及原本服務狀態。它不會把備份設定直接蓋回使用中的設定。斷電、強制終止或持續鎖檔可能中斷此流程。
- 若顯示「自動回復未完成」，請保留備份，在該電腦本機查看失敗步驟及錯誤碼。不要以另一端的設定覆蓋本機，也不要把含設定的備份當成更新包。

## 建置與驗證

在專案根目錄以 Windows x64、.NET Framework 4.8 及 Python 3 執行。先準備已核對的 `target/win-mic/flutter-work/RustDesk-1.5.5-win-x64-microphone.zip`。預期的 SHA-256 固定在 `build.py`，更換套件時需先核對版本、DLL、介面及檔案清單。

```powershell
python -B res/windows-mic-update/build.py
```

建置會先以暫存目錄、測試設定和模擬服務驗證更新與回復，再產生 `target/win-mic/updater` 的單一 EXE 及 SHA-256 校驗檔。正式 EXE 的 `--verify-package` 只檢查內嵌套件，`--check-installed` 另做本機安裝、檔案和服務狀態的唯讀檢查。兩者都不執行更新，結束碼 0 表示通過。

### P0.4 遠端桌面更新

`build_p04.py` 保留上述 R12 套件的 Flutter 介面及音訊元件，只替換 `librustdesk.dll`。此版本沿用同一套備份、回復及服務檢查流程，安裝時仍會短暫中斷 RustDesk 連線。請先結束檔案傳輸。

建置端另需 Python 的 `pefile`。預設使用 `target/nexus-p04/release79.dll` 和程式內指定的 SHA-256。若改用其他已核對的 Windows x64 release 核心，請同時指定檔案及獨立驗證的 SHA-256。建置會檢查雜湊、P0 與 R12 功能標記、原有匯出和相依 DLL，並執行更新程式測試。

```powershell
python -B res/windows-mic-update/build_p04.py
# 使用已核對的替代核心時執行下列指令
python -B res/windows-mic-update/build_p04.py --dll $ReleaseDll --sha256 $ReviewedSha256
```

更新檔和 SHA-256 校驗檔輸出至 `build/RustDesk-Nexus-P04-Windows/`，不會覆寫 R12 的更新檔。版本號 `1.5.5.79` 屬於更新程式，桌面主程式仍顯示 1.5.5。

### 手機連線更新 1.5.5.80

一般使用者可雙擊 `rustdesk-nexus-1.5.5.80-mobile-windows-x64-update.exe`，完成 UAC 確認後等待服務復原和主視窗重開。更新沿用 P0.4 的封裝與回復機制。若要接收 Android 麥克風，請確認 Windows 端已啟用音訊及「允許麥克風直通」，並於錄音應用程式選取 CABLE Output。更新不會開啟麥克風權限或切換音訊裝置。

已開啟 iPhone 聊天輸入的電腦會在原本的 RustDesk 系統匣右鍵選單看到「手機輸入 · 已就緒」，點選可預覽提示。連線時會提示一般聊天、整段輸入、連續聽寫、暫停或單次完成。此功能沿用程式旁既有的空檔 `rustdesk-ios-chat-input.on`，不會自行開啟。未啟用或隱藏系統匣時不顯示此選項。

#### 舊提示工具的移轉與回復

- 更新成功或已是相同版本且通過健康檢查後，原使用者的非升權啟動程序才會核對使用者、工作階段、安裝程式檔、內建提示接收視窗和舊工具。直接以管理員執行會略過個人捷徑。
- 只移轉已核對過的特定舊程式和啟動捷徑組合。`RustDesk 手機輸入提示.lnk` 會從個人啟動資料夾移到 `%LOCALAPPDATA%\RustDeskInputStatus\RustDesk 手機輸入提示.lnk.backup`。不覆寫既有備份，不執行捷徑，保留原有 EXE。若舊工具正在執行，只向符合檢查的本機使用者行程送出正常結束訊息。
- 若路徑、版本、帳號或權限無法核對，會保留舊設定並提示。若停止舊工具失敗，程式會嘗試將同一份捷徑原檔移回。若原位置已出現其他捷徑，會保留備份並提示人工確認。這些步驟獨立於主程式更新，不會回復已通過健康檢查的核心。
- 若日後回復舊核心且必須恢復舊提示工具，在檔案總管輸入 `shell:startup` 開啟自己的啟動資料夾，確認沒有同名捷徑後，將上述備份移回並移除最後的 `.backup` 副檔名。下次登入時會載入舊工具。請勿將個人捷徑或備份傳給別人。

#### 建置

重跑舊版建置時需指定 `--legacy 1.5.5.80` 或 `--legacy 1.5.5.82`，並提供該版已審查核心的 SHA-256。僅 .80 預設使用 `target/nexus-android/win80.dll`。封裝包含 R12 的 91 個檔案，僅替換 Windows 核心，沿用 P0.4 的介面、相依項目與量測版排除檢查，另查驗內建手機輸入提示。建置測試使用隔離的暫存資料夾及模擬舊工具，不會存取真實啟動捷徑。已發布檔案的校驗值以原 Release 為準。

```powershell
python -B res/windows-mic-update/build_mobile.py --legacy 1.5.5.80 --sha256 $ReviewedSha256 --test-only
python -B res/windows-mic-update/build_mobile.py --legacy 1.5.5.82 --dll $ReleaseDll82 --sha256 $ReviewedSha25682 --test-only
```
