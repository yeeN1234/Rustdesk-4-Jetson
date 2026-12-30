# RustDesk Nexus · 虛擬音訊驅動開發版

基於 [RustDesk](https://github.com/rustdesk/rustdesk) 的非官方社群分支。

**僅供開發驗證。** 目前產物沒有 Microsoft 驅動簽章，沒有安裝到使用中的 Windows，也不在 RustDesk 離線更新程式裡。現有兩台電腦可以繼續透過 VB-CABLE 使用單麥與混音。開發包不能直接安裝。

## 兩種輸入

| 操控端操作 | 被控端 RustDesk 寫入的播放端 | 被控端應用程式選擇的錄音端 |
| --- | --- | --- |
| 傳送一支麥克風 | RustDesk Mic Feed | RustDesk Microphone |
| 麥克風加一支麥克風，或加一個程式的聲音 | RustDesk Mix Feed | RustDesk Mix Input |

一個 WaveRT／PortCls 裝置提供兩對獨立端點，介面名稱是 `RustDesk Audio`。應用程式有時會在名字後面加上介面名稱。兩路分流和清除殘音由核心驅動負責。第二音源的選擇、音量及限幅在操控端使用者模式完成，兩個音源只編碼一次。這能避免在目標電腦的核心驅動擷取系統聲音。每個 RustDesk 服務程序仍限制同時一條直通。一般 Windows 程式若有相應的麥克風權限，也可能讀到該虛擬輸入。

- 開發目標為 Windows 11 x64，組建 22621 起。KMDF 1.33，硬體識別字串 `ROOT\RdVirtualAudio`。音訊引擎與驅動之間採 48 kHz、16 位元、雙聲道 PCM，每幀 4 位元組。共用模式可協商 240 幀即 5 ms，實際週期仍待簽章後量測。
- 每對端點有獨立的 20 ms 非分頁記憶體環形緩衝區。沒有兩端同時運作時不累積音訊。溢位丟棄最舊的完整幀，缺資料寫零，停止、切換保護狀態或關閉時清除資料。遇到受保護的內容會阻斷複製。沒有檔案錄音、網路、背景收音程式或自動安裝程序。
- INF 的四個端點都設定關聯和 `NeverSetAsDefaultEndpoint = 0x307`，用意是防止被自動選為播放或錄音預設。安裝後必須再比對六個預設角色。[Microsoft 端點屬性](https://learn.microsoft.com/en-us/windows-hardware/drivers/audio/pkey-audiodevice-neversetasdefaultendpoint)
- RustDesk 僅在偵測到四個預期端點或既有偏好已開啟時顯示「使用 RustDesk Audio 驅動程式」。明確啟用後，預期端點消失、重複、被占用或成為預設喇叭，會拒絕開始。端點字串相符無法證明驅動來源，正式安裝必須另驗證套件簽章。

## 原始碼及授權

此目錄是獨立開發包，依 [Microsoft Public License](LICENSE) 提供。程式源自 [Microsoft Simple Audio Sample 固定版本](https://github.com/microsoft/Windows-driver-samples/tree/bc620750290b6bd463a8168ade5e54255ab9cac7/audio/simpleaudiosample)。`sample.json` 記錄版本與逐檔 SHA-256。建置先驗證原始檔、正規化行尾與行末空白，再套用 `wavert.patch` 及兩個標頭。範例的音調產生器和存檔模組不參與編譯。應用程式只使用標準 Windows 音訊 API，兩者分開建置及發行。SDK、WDK 和第三方驅動沒有隨附。

## 重建與檢查

在 Windows x64 準備 Python 3.10 以上、Git、Visual Studio 2022 C++ x64 Build Tools。在包含 `res` 的目錄執行。首輪加 `--fetch` 下載固定版本的 Microsoft 原始碼和 [SDK／WDK NuGet](https://learn.microsoft.com/en-us/windows-hardware/drivers/install-the-wdk-using-nuget) 到本地 `target/audio-lab`。已快取時可省略該參數離線重建。建置不需要提升權限。

```powershell
python -B res/windows-audio-driver/build.py --fetch
python -B res/windows-audio-driver/build.py
python -B res/windows-audio-driver/test_build.py -v
```

建置會核對 x64 核心映像、ASLR、完整性檢查、NX、CFG、區段對齊、可寫且可執行區段，以及幾種不應出現的檔案匯入。WDK 執行 InfVerif 的 Universal、Windows Driver 和 WHQL 相關檢查、ApiValidator 和 Inf2Cat。輸出只允許 `RdVirtual.sys`、`RdVirtual.inf` 和 `rdvirtual.cat`，放在 `target/audio-lab/driver/unsigned`。目錄檔產生成功僅表示通過可簽署性檢查。

在 x64 Native Tools 命令列執行可攜式測試，無須安裝驅動。測試包含兩路隔離、保護、清除、DMA 跨界、欠載、溢位與十萬次隨機操作的參考佇列比對。用 5 ms 寫入配 10 ms 讀取、10 ms 寫入配 5 ms 讀取，各模擬 300 秒的 PCM 資料並逐位元組比對。另以暫存副本檢查能否拒絕有異動的快取與不合規的 SYS。

```bat
cl /nologo /std:c++17 /O2 /EHsc /W4 /WX /sdl res\windows-audio-driver\route_test.cpp /Fo:target\audio-lab\route.obj /Fe:target\audio-lab\route-test.exe
target\audio-lab\route-test.exe
```

## 離線 CAB 審查

此步驟使用已驗證的 WDK 快取，另建含對應公開符號的版本。執行後會在 `target/audio-lab/driver/review-*` 新增一份未簽章的 CAB、公開 PDB 和獨立的三檔套件。每次都使用新的輸出目錄，避免增量 PDB 留下舊路徑。工作磁碟根目錄需要能建立一次性的 `RdLink*` 暫存資料夾。無法建立時請在可寫入的開發磁碟建置，無須提升系統權限。

```powershell
python -B res/windows-audio-driver/review_cab.py
```

CAB 內只有 `RdVirtual` 目錄下的 INF、SYS、CAT 及公開 PDB。連結器透過 `/PDBSTRIPPED` 移除私有符號，SYS 只留下 PDB 檔名。建置時檢查對應的識別與版次，排除工作目錄與使用者路徑，再用 Windows 工具展開 CAB 逐位元組比對。私有 PDB 留在暫存建置區，完成後即清除。這份含符號的 SYS 和一般開發輸出的雜湊值不同，不可交叉替換 CAT 或 PDB。[Microsoft 的提交格式](https://learn.microsoft.com/en-us/windows-hardware/drivers/dashboard/code-signing-attestation) · [公開 PDB](https://learn.microsoft.com/en-us/cpp/build/reference/pdbstripped-strip-private-symbols?view=msvc-170)

這只完成本機封裝演練，未使用任何憑證或提交到外部。證明簽章是測試路線。正式散布另需依發行方式完成相應的測試、身分和簽章檢查。[Microsoft 的驅動簽署選項](https://learn.microsoft.com/en-us/windows-hardware/drivers/dashboard/driver-signing-offerings)

## 檢查回傳的簽署包

把回傳的三個檔案放在新的空目錄，保留原來的未簽章開發包，再執行以下唯讀檢查。腳本以固定 SHA-256 的 SDK 快取比對 SignTool，檢查核心映像，再用 `/kp` 驗證 CAT，並分別用 `/kp /c` 指定同一份 CAT 驗證 INF 和 SYS。任何一項警告或失敗都會以非零狀態離開。這次以實際未簽署套件測試，三項全數被拒絕。即使通過本機政策，仍要由維護者對照回傳身分、產品與簽署來源，並在目標系統驗證載入。[SignTool 的核心簽章及成員檢查](https://learn.microsoft.com/en-us/windows-hardware/drivers/devtest/signtool)

```powershell
python -B res/windows-audio-driver/verify_signatures.py .\returned-project-driver
```

## 簽署及上機排程

1. 由擁有發行身分的維護者確認硬體開發人員帳號、憑證、產品命名及散布方式。透過 Microsoft 支援的流程取得簽章。未授權送件、沒有對外傳送檔案，也不會關閉 Secure Boot、記憶體完整性或驅動簽章強制。[核心模式簽章政策](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/kernel-mode-code-signing-policy--windows-vista-and-later-) · [證明簽章適用限制](https://learn.microsoft.com/en-us/windows-hardware/drivers/dashboard/code-signing-attestation)
2. 收到正式套件後，以 SignTool 的核心模式政策驗證 Microsoft 目錄簽章及 SYS、INF 的目錄成員資格。先在可復原的 Windows 11 測試機做根裝置建立、安裝、重啟、升級和移除，核對名稱、四個端點及六個預設角色。一般電腦保留 VB-CABLE，直到通過這一階段。
3. 驗證兩路各自播放不同的合成音，互相無串音。涵蓋共用模式 5／10 ms、停止後無殘音、裝置忙碌、睡眠喚醒、服務重啟、保護內容阻斷以及拔除流程。使用 Driver Verifier、HVCI 及適用的 HLK 音訊測試，記錄延遲與異常。[Microsoft 程式碼完整性檢查](https://learn.microsoft.com/en-us/windows-hardware/drivers/devtest/code-integrity-checking)
4. 真機通過後才將驅動列為可選安裝項。必須能獨立移除、回到 VB-CABLE、保持服務 ID 和音訊預設，並在兩台機器驗證直通與混音。未通過前不能宣稱自有驅動的實機延遲或相容性。
