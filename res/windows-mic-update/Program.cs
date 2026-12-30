using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Security.Principal;
using System.Threading;
using System.Windows.Forms;
using Timer = System.Windows.Forms.Timer;

[assembly: AssemblyTitle("RustDesk Nexus 麥克風與混音更新程式")]
[assembly: AssemblyProduct("RustDesk Nexus")]
[assembly: AssemblyDescription("RustDesk Nexus is an unofficial community fork based on RustDesk.")]
[assembly: AssemblyVersion(RdUpdate.Build.Version)]
[assembly: AssemblyFileVersion(RdUpdate.Build.Version)]

namespace RdUpdate {
    internal static class Program {
        const string Title = "RustDesk Nexus 麥克風與混音更新";
        internal const int Success = 0, Failed = 1, Cancelled = 2, Unchanged = 3, Recovered = 4;

        static void Alert(string message) {
            MessageBox.Show(message, Title, MessageBoxButtons.OK, MessageBoxIcon.Information);
        }

        [STAThread]
        static int Main(string[] args) {
            bool verify = args.Length == 1 && args[0] == "--verify-package";
            bool inspect = args.Length == 1 && args[0] == "--check-installed";
            bool worker = args.Length == 1 && args[0] == "--apply";
            try {
                if (verify) {
                    using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("payload.zip"))
                        Engine.CheckArchive(stream);
                    return Success;
                }
                if (inspect) {
                    var host = new WindowsHost();
                    new Engine(host, delegate { }).Preflight();
                    GC.KeepAlive(host.BuildDate);
                    GC.KeepAlive(host.Running);
                    return Success;
                }
                if (args.Length != 0 && !worker) return Failed;
                Application.EnableVisualStyles();
                Application.SetCompatibleTextRenderingDefault(false);
                bool admin = new WindowsPrincipal(WindowsIdentity.GetCurrent())
                    .IsInRole(WindowsBuiltInRole.Administrator);
                if (!admin) {
                    if (worker) throw new UpdateError("無法取得系統管理員權限。");
                    // Keep the original desktop token for relaunch. No shell commands,
                    // user-supplied arguments or files from the download folder are used.
                    int result;
                    var start = new ProcessStartInfo(Application.ExecutablePath, "--apply") {
                        Verb = "runas", UseShellExecute = true,
                        WorkingDirectory = Environment.SystemDirectory
                    };
                    using (var child = Process.Start(start)) {
                        child.WaitForExit();
                        result = child.ExitCode;
                    }
                    if (result == Success || result == Recovered) {
                        try { new WindowsHost().LaunchDesktop(); }
                        catch { Alert("請從原本的捷徑重新開啟 RustDesk。"); }
                    }
                    return result;
                }
                Directory.SetCurrentDirectory(Environment.SystemDirectory);
                bool created;
                using (var guard = new Mutex(true, @"Global\RustDesk.Microphone.Update", out created)) {
                    if (!created) throw new UpdateError("另一個 RustDesk 更新程式正在執行。");
                    using (var form = new UpdateForm()) {
                        Application.Run(form);
                        return form.Result;
                    }
                }
            } catch (Exception ex) {
                if (verify || inspect) return Failed;
                var win = ex as Win32Exception;
                if (win != null && win.NativeErrorCode == 1223) return Cancelled;
                Alert(ex is UpdateError ? ex.Message : "無法啟動更新程式。錯誤碼 " + ex.HResult.ToString("X8"));
                return Failed;
            }
        }
    }

    internal sealed class UpdateForm : Form {
        readonly Label heading = new Label(), status = new Label(), detail = new Label();
        readonly ProgressBar bar = new ProgressBar();
        readonly Button action = new Button();
        readonly Timer timer = new Timer { Interval = 1000 };
        bool busy, done;
        int seconds = 5;
        internal int Result = Program.Cancelled;

        internal UpdateForm() {
            AutoScaleDimensions = new SizeF(96, 96);
            AutoScaleMode = AutoScaleMode.Dpi;
            Text = "RustDesk Nexus    ·    Windows x64";
            Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath);
            Font = new Font("Microsoft JhengHei UI", 10f);
            BackColor = Color.White;
            ForeColor = Color.FromArgb(38, 52, 76);
            StartPosition = FormStartPosition.CenterScreen;
            FormBorderStyle = FormBorderStyle.FixedSingle;
            MaximizeBox = false;
            ClientSize = new Size(580, 348);

            var badge = new Label { Text = "RustDesk Nexus    /    1.5.5 r12    ·    麥克風直通與混音",
                ForeColor = Color.FromArgb(26, 93, 184), Font = new Font(Font, FontStyle.Bold) };
            badge.SetBounds(28, 22, 524, 24);
            heading.SetBounds(26, 56, 528, 42);
            heading.Font = new Font(Font.FontFamily, 17f, FontStyle.Bold);
            heading.Text = "更新前會先備份程式與設定";
            status.SetBounds(28, 112, 524, 30);
            status.Text = "5 秒後自動開始，現有的遠端連線會暫時中斷。";
            bar.SetBounds(30, 146, 520, 12);
            detail.SetBounds(28, 179, 524, 102);
            detail.ForeColor = Color.FromArgb(69, 87, 111);
            detail.Text = "RustDesk Nexus 是基於 RustDesk 的非官方社群分支。\r\n更新會保留這台電腦的 RustDesk ID、連線設定和額外元件。\r\n請先完成檔案傳輸。更新期間請勿關機或重新啟動。";
            action.SetBounds(414, 289, 136, 38);
            action.Text = "取消更新";
            action.FlatStyle = FlatStyle.Flat;
            action.FlatAppearance.BorderSize = 0;
            action.BackColor = Color.FromArgb(29, 94, 181);
            action.ForeColor = Color.White;
            action.Click += delegate { if (!busy) Close(); };
            Controls.AddRange(new Control[] { badge, heading, status, bar, detail, action });
            FormClosing += (s, e) => { if (busy && e.CloseReason == CloseReason.UserClosing) e.Cancel = true; };
            timer.Tick += Tick;
            Shown += delegate { timer.Start(); };
            FormClosed += delegate { timer.Dispose(); };
        }

        void Tick(object sender, EventArgs args) {
            if (done) {
                if (--seconds <= 0) Close();
                return;
            }
            if (--seconds > 0) {
                status.Text = seconds + " 秒後自動開始，現有的遠端連線會暫時中斷。";
                return;
            }
            timer.Stop();
            busy = true;
            action.Visible = false;
            heading.Text = "正在更新 RustDesk Nexus";
            detail.Text = "重新啟動服務後會自動檢查連線核心。\r\n若更新失敗，程式會嘗試回復原本的檔案與服務。";
            var background = new BackgroundWorker { WorkerReportsProgress = true };
            Engine engine = null;
            background.DoWork += (s, e) => {
                engine = new Engine(new WindowsHost(), (text, value) => background.ReportProgress(value, text));
                e.Result = engine.Run();
            };
            background.ProgressChanged += (s, e) => {
                status.Text = (string)e.UserState;
                bar.Value = e.ProgressPercentage;
            };
            background.RunWorkerCompleted += (s, e) => {
                busy = false;
                done = true;
                action.Visible = true;
                action.Text = "關閉";
                string backup = engine == null || engine.Backup == null ? "" : "\r\n備份位置　" + engine.Backup;
                if (e.Error != null) {
                    bool restored = engine != null && engine.RolledBack;
                    bool failed = engine != null && engine.RecoveryFailed;
                    Result = restored ? Program.Recovered : Program.Failed;
                    heading.Text = failed ? "自動回復未完成" : restored ? "已回復原本版本" : "未執行更新";
                    status.Text = "未完成的步驟　" + (engine == null ? "檢查原有安裝" : engine.Phase);
                    detail.Text = (e.Error is UpdateError ? e.Error.Message :
                        "請檢查檔案占用、資料夾權限及磁碟空間。錯誤碼 " + e.Error.HResult.ToString("X8")) + backup;
                    bar.Visible = false;
                    return;
                }
                bool changed = (bool)e.Result;
                Result = changed ? Program.Success : Program.Unchanged;
                heading.Text = changed ? "更新完成" : "已是這個版本";
                status.Text = "服務與被控端核心已通過檢查。";
                bar.Value = 100;
                detail.Text = "接收端請在「安全 → 權限」啟用「允許麥克風直通」。\r\n操控端可用麥克風旁的選單選擇裝置或混音。" + backup;
                action.Text = "完成";
                seconds = 8;
                timer.Start();
            };
            background.RunWorkerAsync();
        }
    }
}
