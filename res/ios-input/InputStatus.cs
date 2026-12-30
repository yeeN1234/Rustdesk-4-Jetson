// Built separately from RustDesk so replacing librustdesk.dll cannot remove the update notice.
using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Windows.Forms;

namespace RustDeskIosInput
{
    internal enum Health { Ready, Disabled, Replaced, Unavailable }

    internal static class Program
    {
        [STAThread]
        private static int Main(string[] args)
        {
            string folder = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "RustDesk");
            if (args.Length == 1 && args[0] == "--check")
                return (int)Inspect(folder);
            bool first;
            using (var mutex = new System.Threading.Mutex(true, @"Local\RustDesk.iOSInput.Status.v2", out first))
            {
                if (!first) return 0;
                Application.EnableVisualStyles();
                Application.SetCompatibleTextRenderingDefault(false);
                using (var status = new StatusApp(folder))
                    Application.Run(status);
            }
            return 0;
        }

        internal static Health Inspect(string folder)
        {
            try
            {
                string file = Path.Combine(folder, "librustdesk.dll");
                using (var stream = File.Open(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                using (var sha = SHA256.Create())
                {
                    string hash = BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", "");
                    if (hash != BuildInfo.DllHash) return Health.Replaced;
                }
                var marker = new FileInfo(Path.Combine(folder, "rustdesk-ios-chat-input.on"));
                return marker.Exists && marker.Length == 0 ? Health.Ready : Health.Disabled;
            }
            catch (IOException) { return Health.Unavailable; }
            catch (UnauthorizedAccessException) { return Health.Unavailable; }
            catch (CryptographicException) { return Health.Unavailable; }
        }
    }

    // This message-only window accepts five display codes. It never receives text or sends input.
    internal sealed class StatusWindow : NativeWindow, IDisposable
    {
        private readonly Action<int> show;
        internal StatusWindow(Action<int> show)
        {
            this.show = show;
            CreateHandle(new CreateParams {
                Caption = "RustDesk.iOSInput.Status.v2", Parent = new IntPtr(-3) // HWND_MESSAGE
            });
        }
        protected override void WndProc(ref Message msg)
        {
            if (msg.Msg == 0x8000 + 0x355 && msg.LParam == IntPtr.Zero)
            {
                long state = msg.WParam.ToInt64();
                if (state >= 1 && state <= 5) show((int)state);
                return;
            }
            base.WndProc(ref msg);
        }
        public void Dispose() { DestroyHandle(); }
    }

    internal sealed class Indicator : Form
    {
        [DllImport("user32.dll")]
        private static extern IntPtr SetFocus(IntPtr window);
        [DllImport("user32.dll", SetLastError = true)]
        private static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y,
                                                int width, int height, uint flags);

        private readonly Timer hide = new Timer();
        private readonly Font title = new Font("Microsoft JhengHei UI", 11, FontStyle.Bold);
        private readonly Font subtitle = new Font("Microsoft JhengHei UI", 9);
        private string caption, detail;
        private Color accent;
        internal Indicator()
        {
            FormBorderStyle = FormBorderStyle.None;
            StartPosition = FormStartPosition.Manual;
            ShowInTaskbar = false;
            TopMost = true;
            DoubleBuffered = true;
            BackColor = Color.FromArgb(25, 33, 46);
            Opacity = 0.96;
            AutoScaleMode = AutoScaleMode.None;
            hide.Tick += delegate { hide.Stop(); Display(false); };
        }
        private void Display(bool show)
        {
            // HWND_TOPMOST, SWP_NOACTIVATE and SWP_SHOWWINDOW / SWP_HIDEWINDOW.
            if (!SetWindowPos(Handle, new IntPtr(-1), 0, 0, 0, 0, 0x13u | (show ? 0x40u : 0x80u)))
                System.Diagnostics.Trace.WriteLine("Input indicator display failed: " + Marshal.GetLastWin32Error());
        }
        protected override void CreateHandle()
        {
            base.CreateHandle();
            // Windows can assign the first top-level window the new thread's local focus.
            if (Focused) SetFocus(IntPtr.Zero);
        }
        protected override CreateParams CreateParams
        {
            get
            {
                var p = base.CreateParams;
                // NOACTIVATE, TOOLWINDOW, LAYERED and TRANSPARENT keep focus and clicks in the editor.
                p.ExStyle |= 0x08000000 | 0x80 | 0x80000 | 0x20 | 0x08;
                return p;
            }
        }
        internal void Present(string caption, string detail, Color accent, int milliseconds)
        {
            this.caption = caption;
            this.detail = detail;
            this.accent = accent;
            var area = Screen.FromPoint(Cursor.Position).WorkingArea;
            int h = title.Height + subtitle.Height + 30;
            int w = Math.Max(290, Math.Max(TextRenderer.MeasureText(caption, title).Width,
                                           TextRenderer.MeasureText(detail, subtitle).Width) + 66);
            w = Math.Min(w, area.Width - 32);
            Bounds = new Rectangle(area.Right - w - 16, area.Bottom - h - 16, w, h);
            using (var path = new GraphicsPath())
            {
                const int d = 22;
                path.AddArc(0, 0, d, d, 180, 90);
                path.AddArc(w - d, 0, d, d, 270, 90);
                path.AddArc(w - d, h - d, d, d, 0, 90);
                path.AddArc(0, h - d, d, d, 90, 90);
                path.CloseFigure();
                Region = new Region(path);
            }
            hide.Stop();
            hide.Interval = milliseconds;
            Display(true);
            Invalidate();
            hide.Start();
        }
        protected override void OnPaint(PaintEventArgs e)
        {
            base.OnPaint(e);
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
            using (var dot = new SolidBrush(accent))
                e.Graphics.FillEllipse(dot, 17, (Height - 12) / 2, 12, 12);
            TextRenderer.DrawText(e.Graphics, caption, title, new Point(40, 12), Color.White);
            TextRenderer.DrawText(e.Graphics, detail, subtitle, new Point(40, title.Height + 17),
                                  Color.FromArgb(201, 213, 232));
        }
        protected override void Dispose(bool disposing)
        {
            if (disposing) { hide.Dispose(); title.Dispose(); subtitle.Dispose(); }
            base.Dispose(disposing);
        }
    }

    internal sealed class StatusApp : ApplicationContext
    {
        private static readonly Color Green = Color.FromArgb(61, 215, 168);
        private static readonly Color Blue = Color.FromArgb(100, 176, 255);
        private static readonly Color Amber = Color.FromArgb(255, 190, 84);
        private readonly DllMonitor monitor;
        private readonly Indicator indicator = new Indicator();
        private readonly StatusWindow receiver;
        private readonly NotifyIcon tray = new NotifyIcon();
        private readonly ContextMenuStrip menu = new ContextMenuStrip();

        internal StatusApp(string folder)
        {
            menu.Items.Add("RustDesk Nexus 手機輸入").Enabled = false;
            menu.Items.Add("重新檢查版本", null, (s, e) => monitor.Verify(true));
            menu.Items.Add("預覽浮動提示", null, (s, e) =>
                indicator.Present("提示預覽", "連續聽寫會寫入同一個欄位", Green, 3000));
            menu.Items.Add(new ToolStripSeparator());
            menu.Items.Add("結束提示與版本檢查", null, (s, e) => ExitThread());
            tray.ContextMenuStrip = menu;
            tray.DoubleClick += (s, e) => monitor.Verify(true);
            monitor = new DllMonitor(folder, indicator, ShowHealth);
            receiver = new StatusWindow(ShowMode);
            tray.Visible = true;
        }
        private void ShowHealth(Health result, bool announce)
        {
            string label, help;
            switch (result)
            {
                case Health.Ready:
                    label = "手機輸入已就緒"; help = "在 iPhone 聊天傳送 /輸入 或 /連續"; break;
                case Health.Disabled:
                    label = "手機輸入已停用"; help = "聊天輸入開關未開啟"; break;
                case Health.Replaced:
                    label = "RustDesk Nexus 程式庫已更換"; help = "請確認版本並安裝相容的手機輸入版"; break;
                default:
                    label = "暫時無法確認 RustDesk Nexus 版本"; help = "稍後會自動重新檢查"; break;
            }
            bool ok = result == Health.Ready;
            tray.Text = "RustDesk Nexus · " + label;
            tray.Icon = ok ? SystemIcons.Information : SystemIcons.Warning;
            menu.Items[0].Text = label;
            if (announce) indicator.Present(label, help, ok ? Green : Amber, ok ? 3200 : 9000);
        }
        private void ShowMode(int state)
        {
            if (monitor.Current != Health.Ready) return;
            switch (state)
            {
                case 1: indicator.Present("一般聊天", "傳送 /輸入 或 /連續 開始", Blue, 2600); break;
                case 2: indicator.Present("整段輸入", "已綁定文字欄位，/聊天 可結束", Green, 2600); break;
                case 3: indicator.Present("連續聽寫", "繼續寫入同一欄位，/聊天 可結束", Green, 3000); break;
                case 4: indicator.Present("輸入已暫停", "點選文字欄位後再送 /輸入 或 /連續", Amber, 4200); break;
                case 5: indicator.Present("單次輸入完成", "已回到一般聊天", Blue, 2600); break;
            }
        }
        protected override void Dispose(bool disposing)
        {
            if (disposing)
            {
                monitor.Dispose();
                receiver.Dispose();
                indicator.Dispose();
                tray.Visible = false;
                tray.Dispose();
                menu.Dispose();
            }
            base.Dispose(disposing);
        }
    }

    internal sealed class DllMonitor : IDisposable
    {
        private readonly string folder;
        private readonly Control dispatcher;
        private readonly Action<Health, bool> changed;
        private readonly Timer settle = new Timer { Interval = 3500 };
        private readonly Timer poll = new Timer { Interval = 60000 };
        private FileSystemWatcher watcher;
        private DateTime dllWriteTime;
        private DateTime markerWriteTime;
        internal Health? Current { get; private set; }

        internal DllMonitor(string folder, Control dispatcher, Action<Health, bool> changed)
        {
            this.folder = folder;
            this.dispatcher = dispatcher;
            this.changed = changed;
            settle.Tick += (s, e) => { settle.Stop(); Verify(false); };
            poll.Tick += (s, e) => {
                if (watcher == null) Watch();
                if (watcher == null || Current == Health.Unavailable ||
                    dllWriteTime != Modified("librustdesk.dll") ||
                    markerWriteTime != Modified("rustdesk-ios-chat-input.on"))
                    Verify(false);
            };
            Watch();
            Verify(false);
            poll.Start();
        }

        private void Watch()
        {
            if (!Directory.Exists(folder)) return;
            try
            {
                // Marshal the file events to the same thread that owns the notify icon.
                var handle = dispatcher.Handle;
                watcher = new FileSystemWatcher(folder) {
                    SynchronizingObject = dispatcher,
                    NotifyFilter = NotifyFilters.FileName | NotifyFilters.LastWrite | NotifyFilters.Size
                };
                watcher.Changed += OnChange;
                watcher.Created += OnChange;
                watcher.Deleted += OnChange;
                watcher.Renamed += OnChange;
                watcher.Error += (s, e) => { StopWatching(); ScheduleCheck(); };
                watcher.EnableRaisingEvents = true;
            }
            catch (IOException) { StopWatching(); }
            catch (UnauthorizedAccessException) { StopWatching(); }
            catch (ArgumentException) { StopWatching(); }
        }
        private void StopWatching()
        {
            if (watcher != null) { watcher.Dispose(); watcher = null; }
        }
        private static bool Relevant(string name)
        {
            return String.Equals(name, "librustdesk.dll", StringComparison.OrdinalIgnoreCase) ||
                   String.Equals(name, "rustdesk-ios-chat-input.on", StringComparison.OrdinalIgnoreCase);
        }
        private void OnChange(object sender, FileSystemEventArgs args)
        {
            var rename = args as RenamedEventArgs;
            if (Relevant(args.Name) || (rename != null && Relevant(rename.OldName))) ScheduleCheck();
        }
        private void ScheduleCheck() { settle.Stop(); settle.Start(); }
        private DateTime Modified(string name)
        {
            try { return File.GetLastWriteTimeUtc(Path.Combine(folder, name)); }
            catch (IOException) { return DateTime.MinValue; }
            catch (UnauthorizedAccessException) { return DateTime.MinValue; }
        }
        internal void Verify(bool manual)
        {
            dllWriteTime = Modified("librustdesk.dll");
            markerWriteTime = Modified("rustdesk-ios-chat-input.on");
            var result = Program.Inspect(folder);
            if (!manual && result == Current) return;
            bool announce = manual || Current.HasValue || result != Health.Ready;
            Current = result;
            changed(result, announce);
        }
        public void Dispose()
        {
            StopWatching();
            settle.Dispose();
            poll.Dispose();
        }
    }
}
