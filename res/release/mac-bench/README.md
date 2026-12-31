# Mac 本機解碼測試

使用合成影像，無須桌面或麥克風授權。輸入為一條視訊軌的 MP4，AVAssetReader 保留壓縮格式，VideoToolbox 同步解碼成 8-bit NV12。全程只輸出統計數字，沒有顯示或儲存解碼畫面。

## 產生兩份相同內容的片段

在有 FFmpeg、libx264 和 libx265 的電腦執行。此例使用 8 秒 1080p60、每秒一個關鍵幀，停用 B 幀，便於檢查壓縮封包與輸出畫面的對應關係。

```sh
ffmpeg -nostdin -n -v error -f lavfi -i testsrc2=size=1920x1080:rate=60 -frames:v 480 -an -pix_fmt yuv420p -b:v 6M -maxrate 8M -bufsize 12M -c:v libx264 -preset veryfast -profile:v high -tag:v avc1 -bf 0 -g 60 -keyint_min 60 -sc_threshold 0 -movflags +faststart h264.mp4
ffmpeg -nostdin -n -v error -f lavfi -i testsrc2=size=1920x1080:rate=60 -frames:v 480 -an -pix_fmt yuv420p -b:v 6M -maxrate 8M -bufsize 12M -c:v libx265 -preset veryfast -profile:v main -tag:v hvc1 -x265-params bframes=0:keyint=60:min-keyint=60:scenecut=0 -movflags +faststart h265.mp4
```

## 在 Mac 編譯及執行

將測試程式與兩個影片放在同一個測試目錄，使用 macOS 12 或以上和 Xcode Command Line Tools。

```sh
clang -O2 -std=gnu11 -fobjc-arc -mmacosx-version-min=12.0 -Wno-deprecated-declarations vtbench.m -framework Foundation -framework AVFoundation -framework CoreMedia -framework CoreVideo -framework VideoToolbox -o vtbench
for round in 1 2 3; do
    ./vtbench h264.mp4
    ./vtbench h265.mp4
done
./vtbench h264.mp4 480 60 --software
```

最後一行要求停用硬體加速，便於和自動選擇解碼器的結果比較。參數 480 和 60 為預期幀數和來源 FPS。可換成其他整數幀數與固定幀率的合成檔。

## 數字讀法

- `hw_possible` 是裝置對編碼類型的能力查詢，`hw_used` 才是此解碼工作階段的狀態。若值是 `unknown`，保留 `hw_query` 狀態碼，不能推斷為軟解。
- `fps_decoded` 為成功幀數除以整個同步解碼迴圈耗時。輸入預先載入，不依照播放時間等待。實測包括第一幀，排除讀檔、拆封裝及建立工作階段的時間。遠端連線還有影像擷取、編碼、傳輸、顯示等成本。
- `failed` 包含 API 錯誤、解碼器丟幀、回呼次數不符及影像尺寸或格式不符。結束碼 0 表示每一幀都成功，1 表示有失敗幀，2 表示檔案或初始化失敗。
- `p50_ms`、`p95_ms`、`p99_ms` 使用成功幀的同步呼叫耗時，以最近秩計算。每幀超過來源幀率預算者列入 `over_budget`，60 FPS 約為 16.67 ms。慢幀仍可以解碼成功。
- `cpu_pct` 以一個邏輯核心為 100%，僅含該行程的 CPU 使用時間，未計入系統解碼服務或 GPU 的負載。

介面依據包括 Apple 的[壓縮樣本輸出說明](https://developer.apple.com/documentation/avfoundation/avassetreadertrackoutput/outputsettings)、[同步解碼呼叫](https://developer.apple.com/documentation/videotoolbox/vtdecompressionsessiondecodeframe%28_%3Asamplebuffer%3Aflags%3Aframerefcon%3Ainfoflagsout%3A%29)與[實際硬體加速狀態](https://developer.apple.com/documentation/videotoolbox/kvtdecompressionpropertykey_usinghardwareacceleratedvideodecoder)。
