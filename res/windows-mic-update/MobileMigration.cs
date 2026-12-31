using Microsoft.Win32.SafeHandles;
using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Security.Principal;
using System.Text;
using System.Threading;

namespace RdUpdate {
    // Executed only by the unelevated desktop launcher after the service update
    // has succeeded. No shortcut is followed, executed, copied into Program
    // Files, or touched by the elevated worker.
    internal static class MobileMigration {
        internal const string Link = "RustDesk 手機輸入提示.lnk";
        const string Companion = "RustDeskInputStatus";
        const string OldExeHash = "43C47D1D9D73892AFD6E86134A427334C37E749401659AFC5EA45188F9272420";
        // Only the reviewed launcher with a direct local target and no arguments.
        // Even a differently generated shortcut must be left for manual review.
        const string OldLinkHash = "3412D630E3BBC30AD43E59D982A3C096CC8CC660FCBCB738E9B7D88C7D1E5F5B";
        const string LegacyTitle = "RustDesk.iOSInput.Status.v2";
        const string TrayTitle = "RustDesk.iOSInput.Tray.v3";
        const string Skipped = "RustDesk 已更新。無法確認手機輸入提示工具、啟動捷徑或新系統匣的狀態，已略過整合。請先開啟 RustDesk，再用原帳號雙擊本更新檔。";
        static readonly IntPtr MessageOnly = new IntPtr(-3);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
        [DllImport("user32.dll")]
        static extern IntPtr GetShellWindow();
        [DllImport("user32.dll")]
        static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        static extern bool PostThreadMessage(uint thread, uint msg, IntPtr wParam, IntPtr lParam);
        [DllImport("advapi32.dll")]
        static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
        [DllImport("kernel32.dll")]
        static extern bool CloseHandle(IntPtr handle);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        static extern SafeFileHandle CreateFile(string name, uint access, uint share, IntPtr security,
            uint disposition, uint flags, IntPtr template);
        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool SetFileInformationByHandle(SafeFileHandle file, int type, byte[] info, int size);

        static bool Same(string a, string b) {
            return String.Equals(a, b, StringComparison.OrdinalIgnoreCase);
        }

        static bool SameUser(Process process) {
            using (var current = Process.GetCurrentProcess())
                if (process.SessionId != current.SessionId) return false;
            IntPtr token;
            if (!OpenProcessToken(process.Handle, 8 /* TOKEN_QUERY */, out token)) return false;
            try {
                using (var owner = new WindowsIdentity(token))
                using (var user = WindowsIdentity.GetCurrent())
                    return owner.User == user.User;
            } finally { CloseHandle(token); }
        }

        static bool IsDesktopUser() {
            using (var current = WindowsIdentity.GetCurrent())
                if (new WindowsPrincipal(current).IsInRole(WindowsBuiltInRole.Administrator)) return false;
            int pid;
            var shell = GetShellWindow();
            if (shell == IntPtr.Zero || GetWindowThreadProcessId(shell, out pid) == 0) return false;
            using (var desktop = Process.GetProcessById(pid))
                return SameUser(desktop) && !desktop.HasExited;
        }

        static bool UnchangedSinceStart(string file, Process process) {
            var start = process.StartTime.ToUniversalTime();
            return File.GetCreationTimeUtc(file) <= start && File.GetLastWriteTimeUtc(file) <= start;
        }

        static bool TrayReady(string exe, string core) {
            int pid;
            var tray = FindWindowEx(MessageOnly, IntPtr.Zero, null, TrayTitle);
            if (tray == IntPtr.Zero || GetWindowThreadProcessId(tray, out pid) == 0) return false;
            using (var process = Process.GetProcessById(pid))
                return SameUser(process) && Same(process.MainModule.FileName, exe) &&
                    UnchangedSinceStart(exe, process) && UnchangedSinceStart(core, process) && process.Modules.Cast<ProcessModule>()
                        .Any(m => Same(m.FileName, core)) && !process.HasExited;
        }

        internal static bool StopCompanion(string exe, string title) {
            var window = FindWindowEx(MessageOnly, IntPtr.Zero, null, title);
            if (window == IntPtr.Zero) {
                // No helper is also a valid state. Do not assume that a process
                // with the same name but no protocol window is the old tool.
                var matches = Process.GetProcessesByName(Path.GetFileNameWithoutExtension(exe));
                try {
                    using (var current = Process.GetCurrentProcess())
                        return !matches.Any(p => p.SessionId == current.SessionId);
                } finally { foreach (var p in matches) p.Dispose(); }
            }
            int pid, confirmed;
            uint thread = GetWindowThreadProcessId(window, out pid);
            if (thread == 0) return false;
            using (var process = Process.GetProcessById(pid)) {
                // Keep the process handle while validating the SID, session, exact
                // image and message thread. WM_QUIT lets WinForms remove the icon.
                if (!SameUser(process) || !Same(process.MainModule.FileName, exe) ||
                    !UnchangedSinceStart(exe, process) || process.HasExited ||
                    GetWindowThreadProcessId(window, out confirmed) != thread || confirmed != pid)
                    return false;
                return PostThreadMessage(thread, 0x0012 /* WM_QUIT */, IntPtr.Zero, IntPtr.Zero)
                    && process.WaitForExit(4000);
            }
        }

        static string Digest(Stream file) {
            file.Position = 0;
            using (var sha = SHA256.Create())
                return BitConverter.ToString(sha.ComputeHash(file)).Replace("-", "");
        }

        static FileStream ReadVerified(string path, string expected) {
            Engine.NoLinks(path);
            var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read);
            try {
                Engine.Require(Digest(stream) == expected, "檔案版本不符。");
                return stream;
            } catch { stream.Dispose(); throw; }
        }

        // The verified link uses LinkInfo.LocalBasePath. Read that string without
        // loading shell extensions or resolving any remote targets.
        static bool DirectTarget(Stream link, string exe) {
            link.Position = 0;
            using (var reader = new BinaryReader(link, Encoding.ASCII, true)) {
                if (reader.ReadUInt32() != 0x4c) return false;
                link.Position = 20;
                if (reader.ReadUInt32() != 0x9f) return false;
                link.Position = 0x4c;
                long info = 0x4e + reader.ReadUInt16();
                link.Position = info + 16;
                link.Position = info + reader.ReadUInt32();
                byte[] target = Encoding.Default.GetBytes(exe + "\0");
                return Encoding.Default.GetString(target) == exe + "\0" &&
                    reader.ReadBytes(target.Length).SequenceEqual(target);
            }
        }

        // Same-volume, non-replacing FileRenameInfo. Rename by the verified handle
        // so a replacement .lnk at the old path can never be moved by mistake.
        static bool Rename(SafeFileHandle link, string destination) {
            Engine.NoLinks(destination);
            if (!Environment.Is64BitProcess || File.Exists(destination) || Directory.Exists(destination))
                return false;
            var name = Encoding.Unicode.GetBytes(Path.GetFullPath(destination));
            var data = new byte[20 + name.Length];
            // x64 layout: ReplaceIfExists = FALSE, RootDirectory = NULL.
            Buffer.BlockCopy(BitConverter.GetBytes(name.Length), 0, data, 16, 4);
            Buffer.BlockCopy(name, 0, data, 20, name.Length);
            return SetFileInformationByHandle(link, 3, data, data.Length);
        }

        internal static string Transfer(string exe, string link, string exeHash, string shortcutHash,
                Func<bool> ready, Func<bool> stop) {
            var backup = Path.Combine(Path.GetDirectoryName(exe), Link + ".backup");
            if (!Same(Path.GetFileName(link), Link) || !Same(Path.GetPathRoot(exe), Path.GetPathRoot(link))
                || !ready()) return Skipped;
            Engine.NoLinks(link);
            using (var binary = ReadVerified(exe, exeHash))
            // GENERIC_READ | DELETE, FILE_SHARE_READ, OPEN_EXISTING, OPEN_REPARSE_POINT.
            using (var handle = CreateFile(link, 0x80010000, 1, IntPtr.Zero, 3, 0x00200000, IntPtr.Zero)) {
                if (handle.IsInvalid) return Skipped;
                using (var file = new FileStream(handle, FileAccess.Read)) {
                    if (file.Length > 65536 || Digest(file) != shortcutHash || !DirectTarget(file, exe)
                        || !Rename(handle, backup)) return Skipped;
                    try {
                        if (File.Exists(backup) && !File.Exists(link) && Digest(file) == shortcutHash &&
                            ready() && stop()) return null;
                    } catch { /* Restore the same verified handle below. */ }
                    try {
                        if (Rename(handle, link) && File.Exists(link) && Digest(file) == shortcutHash)
                            return Skipped;
                    } catch { }
                    return "RustDesk 已更新。舊手機輸入捷徑未能自動回復，請保留備份並檢查啟動資料夾。\r\n" + backup;
                }
            }
        }

        internal static string AfterUpdate() {
            try {
                var startup = Environment.GetFolderPath(Environment.SpecialFolder.Startup);
                var local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
                var profile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
                if (!Path.IsPathRooted(profile) || profile.StartsWith(@"\\") ||
                    new DriveInfo(Path.GetPathRoot(profile)).DriveType != DriveType.Fixed ||
                    !Same(startup, Path.Combine(profile, @"AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup")) ||
                    !Same(local, Path.Combine(profile, @"AppData\Local"))) return Skipped;
                var link = Path.Combine(startup, Link);
                Engine.NoLinks(link);
                try {
                    if ((File.GetAttributes(link) & FileAttributes.Directory) != 0) return Skipped;
                } catch (FileNotFoundException) {
                    // A desktop without the old companion needs no migration.
                    return FindWindowEx(MessageOnly, IntPtr.Zero, null, LegacyTitle) == IntPtr.Zero ?
                        null : Skipped;
                }
                if (!IsDesktopUser()) return Skipped;
                var old = Path.Combine(local, Companion, Companion + ".exe");
                var host = new WindowsHost();
                var core = Path.Combine(host.Root, "librustdesk.dll");
                var exe = Path.Combine(host.Root, "rustdesk.exe");
                var flag = Path.Combine(host.Root, "rustdesk-ios-chat-input.on");
                Engine.NoLinks(flag);
                if (!Same(host.Root, Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
                    "RustDesk")) || !host.Running || new FileInfo(flag).Length != 0) return Skipped;
                using (ReadVerified(exe, Build.DesktopHash))
                using (ReadVerified(core, Build.CoreHash)) {
                    var wait = Stopwatch.StartNew();
                    while (!TrayReady(exe, core) && wait.Elapsed.TotalSeconds < 15) Thread.Sleep(300);
                    return Transfer(old, link, OldExeHash, OldLinkHash,
                        () => host.Running && TrayReady(exe, core), () => StopCompanion(old, LegacyTitle));
                }
            } catch { return Skipped; }
        }
    }
}
