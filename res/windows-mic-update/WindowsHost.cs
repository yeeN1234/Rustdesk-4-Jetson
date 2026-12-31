using Microsoft.Win32;
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Management;
using System.Security.AccessControl;
using System.Security.Principal;
using System.ServiceProcess;
using System.Text.RegularExpressions;
using System.Threading;

namespace RdUpdate {
    internal sealed class WindowsHost : IHost {
        const string Service = "RustDesk";
        const string ServiceKey = @"SYSTEM\CurrentControlSet\Services\RustDesk";
        const string Is1 = "{54E86BC2-6C85-41F3-A9EB-1A94AC9B1F93}_is1";
        const string Uninstall = @"Microsoft\Windows\CurrentVersion\Uninstall\";
        readonly string exe, record;
        public string Root { get; private set; }

        static bool Same(string a, string b) {
            return String.Equals(a, b, StringComparison.OrdinalIgnoreCase);
        }

        internal static string ParseImage(string image) {
            var match = Regex.Match(image.Trim(), @"^(?:""([^""]+)""|([^""]+))\s+--service$",
                RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
            string path = match.Groups[1].Success ? match.Groups[1].Value : match.Groups[2].Value;
            Engine.Require(match.Success && Regex.IsMatch(path, @"^[A-Za-z]:\\") &&
                Same(Path.GetFileName(path), "RustDesk.exe") && Same(path, Path.GetFullPath(path)),
                "服務的執行檔路徑不符合 RustDesk 安裝格式。");
            return path;
        }

        static string ServicePath() {
            using (var key = Registry.LocalMachine.OpenSubKey(ServiceKey)) {
                Engine.Require(key != null, "找不到 Windows 版 RustDesk 服務。這個更新檔適用於已安裝服務的電腦。");
                Engine.Require((int)key.GetValue("Start", 4) != 4, "RustDesk 服務已停用，未變更啟動設定。");
                return ParseImage((string)key.GetValue("ImagePath", ""));
            }
        }

        static string Registration(string root) {
            // Same order as get_valid_subkey() in src/platform/windows.rs.
            foreach (string sub in new[] {
                @"SOFTWARE\RustDesk\InstallState\RustDesk",
                @"SOFTWARE\" + Uninstall + Is1, @"SOFTWARE\Wow6432Node\" + Uninstall + Is1,
                @"SOFTWARE\Wow6432Node\" + Uninstall + Service, @"SOFTWARE\" + Uninstall + Service
            }) {
                using (var key = Registry.LocalMachine.OpenSubKey(sub)) {
                    if (key == null) continue;
                    string installed = key.GetValue("InstallLocation") as string;
                    if (String.IsNullOrWhiteSpace(installed)) continue;
                    Engine.Require(Same(installed.Trim().Trim('"').TrimEnd('\\'), root),
                        "服務和安裝紀錄指向不同位置，未變更檔案。");
                    return sub;
                }
            }
            throw new UpdateError("找不到原有 RustDesk 安裝紀錄。請確認這台電腦用的是安裝版。");
        }

        // Refuse a writable installation tree before running the service under SYSTEM.
        static void CheckWriters(FileSystemSecurity acl) {
            const FileSystemRights writes = FileSystemRights.Write | FileSystemRights.Delete |
                FileSystemRights.DeleteSubdirectoriesAndFiles | FileSystemRights.ChangePermissions |
                FileSystemRights.TakeOwnership | (FileSystemRights)0x50000000;
            foreach (FileSystemAccessRule rule in acl.GetAccessRules(true, true, typeof(SecurityIdentifier))) {
                if (rule.AccessControlType != AccessControlType.Allow ||
                    (rule.PropagationFlags & PropagationFlags.InheritOnly) != 0 ||
                    (rule.FileSystemRights & writes) == 0) continue;
                var sid = (SecurityIdentifier)rule.IdentityReference;
                Engine.Require(sid.IsWellKnown(WellKnownSidType.BuiltinAdministratorsSid) ||
                    sid.IsWellKnown(WellKnownSidType.LocalSystemSid) ||
                    sid.Value == "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464",
                    "安裝目錄或程式檔案可由非管理員寫入，無法安全更新系統服務。");
            }
        }

        readonly HashSet<string> checkedFolders = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        internal void CheckTarget(string path) {
            for (string dir = Path.GetDirectoryName(path); dir != null && !Same(dir, Root);
                 dir = Path.GetDirectoryName(dir)) {
                if (Directory.Exists(dir) && checkedFolders.Add(dir))
                    CheckWriters(Directory.GetAccessControl(dir));
            }
            if (File.Exists(path)) CheckWriters(File.GetAccessControl(path));
        }

        public WindowsHost() {
            Engine.Require(Environment.Is64BitProcess, "這份更新僅適用於 64 位元 Windows。");
            exe = ServicePath();
            Root = Path.GetDirectoryName(exe);
            Engine.NoLinks(exe);
            Engine.Require(Root.Length > 3 && new DriveInfo(Path.GetPathRoot(Root)).DriveType == DriveType.Fixed &&
                File.Exists(exe) && File.Exists(Path.Combine(Root, "librustdesk.dll")) &&
                File.Exists(Path.Combine(Root, @"data\app.so")), "找不到完整的 Windows Flutter 安裝版。");
            record = Registration(Root);
            CheckWriters(Directory.GetAccessControl(Root));
            var version = FileVersionInfo.GetVersionInfo(exe);
            Engine.Require(new Version(version.FileMajorPart,version.FileMinorPart,version.FileBuildPart,
                version.FilePrivatePart) <= new Version(Build.DesktopVersion), "目前程式比這版新，未執行降版。");
            using (var reader = new BinaryReader(File.OpenRead(exe))) {
                reader.BaseStream.Position = 0x3c;
                reader.BaseStream.Position = reader.ReadInt32();
                Engine.Require(reader.ReadUInt32() == 0x4550 && reader.ReadUInt16() == 0x8664,
                    "原有程式並非 Windows x64 版。");
            }
        }

        public string BuildDate {
            get {
                using (var key = Registry.LocalMachine.OpenSubKey(record)) {
                    object value = key.GetValue("BuildDate");
                    Engine.Require(value == null || key.GetValueKind("BuildDate") == RegistryValueKind.String,
                        "安裝日期紀錄格式不符。");
                    return (string)value;
                }
            }
            set {
                using (var key = Registry.LocalMachine.OpenSubKey(record, true)) {
                    if (value == null) key.DeleteValue("BuildDate", false);
                    else key.SetValue("BuildDate", value, RegistryValueKind.String);
                }
            }
        }

        public IEnumerable<string> ConfigRoots {
            get {
                const string conf = @"RustDesk\config";
                var win = Environment.GetFolderPath(Environment.SpecialFolder.Windows);
                yield return Path.Combine(win, @"ServiceProfiles\LocalService\AppData\Roaming", conf);
                yield return Path.Combine(win, @"System32\config\systemprofile\AppData\Roaming", conf);
                var roaming = Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);
                if (roaming.Length > 0) yield return Path.Combine(roaming, conf);
                // With over-the-shoulder UAC the desktop may belong to a different user.
                int desktop = Process.GetCurrentProcess().SessionId;
                using (var search = new ManagementObjectSearcher(
                    "SELECT * FROM Win32_Process WHERE Name='explorer.exe' AND SessionId=" + desktop))
                using (var rows = search.Get()) {
                    foreach (ManagementObject shell in rows) {
                        object[] owner = { null };
                        if (Convert.ToUInt32(shell.InvokeMethod("GetOwnerSid", owner)) != 0) continue;
                        var sid = new SecurityIdentifier((string)owner[0]);
                        using (var profile = Registry.LocalMachine.OpenSubKey(
                            @"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\" + sid.Value)) {
                            var path = profile == null ? null : profile.GetValue("ProfileImagePath") as string;
                            if (!String.IsNullOrEmpty(path)) yield return Path.Combine(path, @"AppData\Roaming", conf);
                        }
                    }
                }
            }
        }

        static void Settle(ServiceController sc) {
            sc.Refresh();
            if (sc.Status == ServiceControllerStatus.StopPending)
                sc.WaitForStatus(ServiceControllerStatus.Stopped, TimeSpan.FromSeconds(25));
            if (sc.Status == ServiceControllerStatus.StartPending)
                sc.WaitForStatus(ServiceControllerStatus.Running, TimeSpan.FromSeconds(25));
            Engine.Require(sc.Status == ServiceControllerStatus.Running || sc.Status == ServiceControllerStatus.Stopped,
                "目前的服務狀態無法進行更新。");
        }

        public bool Running {
            get {
                using (var sc = new ServiceController(Service)) {
                    Settle(sc);
                    return sc.Status == ServiceControllerStatus.Running;
                }
            }
        }

        IEnumerable<int> Processes(string role) {
            var scope = new ManagementScope(@"\\.\root\cimv2", new ConnectionOptions { EnablePrivileges = true });
            using (var search = new ManagementObjectSearcher(scope, new ObjectQuery(
                "SELECT ExecutablePath,CommandLine,ProcessId FROM Win32_Process WHERE Name='RustDesk.exe'")))
            using (var rows = search.Get()) {
                foreach (ManagementObject row in rows) {
                    if (!Same((string)row["ExecutablePath"], exe)) continue;
                    if (role != null && !((string)row["CommandLine"] ?? "").TrimEnd().EndsWith(
                        " --" + role, StringComparison.OrdinalIgnoreCase)) continue;
                    yield return Convert.ToInt32(row["ProcessId"]);
                }
            }
        }

        void Close(int pid, bool force) {
            try {
                using (var p = Process.GetProcessById(pid)) {
                    // Keep the handle open while confirming the exact executable and closing it.
                    var handle = p.Handle;
                    if (p.HasExited || !Same(p.MainModule.FileName, exe)) return;
                    if (force) {
                        p.Kill();
                        p.WaitForExit(5000);
                    } else if (p.MainWindowHandle != IntPtr.Zero) p.CloseMainWindow();
                }
            } catch (ArgumentException) { } // Already exited.
              catch (InvalidOperationException) { }
              catch (System.ComponentModel.Win32Exception) {
                if (Processes(null).Contains(pid)) throw;
              }
        }

        public void Stop() {
            Engine.Require(Same(exe, ServicePath()), "服務路徑已變更。");
            using (var sc = new ServiceController(Service)) {
                Settle(sc);
                if (sc.Status == ServiceControllerStatus.Running) {
                    Engine.Require(!sc.DependentServices.Any(s => s.Status != ServiceControllerStatus.Stopped),
                        "另有服務正在使用 RustDesk，未停止相依服務。");
                    sc.Stop();
                    sc.WaitForStatus(ServiceControllerStatus.Stopped, TimeSpan.FromSeconds(25));
                }
            }
            // SCM can report Stopped just before the SYSTEM worker finishes exiting.
            var grace = Stopwatch.StartNew();
            while (grace.ElapsedMilliseconds < 4000 && Processes("server").Any()) Thread.Sleep(250);
            foreach (int pid in Processes(null).ToArray()) Close(pid, false);
            var wait = Stopwatch.StartNew();
            while (wait.ElapsedMilliseconds < 3000 && Processes(null).Any()) Thread.Sleep(250);
            foreach (int pid in Processes(null).ToArray()) Close(pid, true);
            Engine.Require(!Processes(null).Any(), "安裝目錄中的 RustDesk 仍在執行。");
        }

        public void Start() {
            Engine.Require(Same(exe, ServicePath()), "服務路徑已變更。");
            using (var sc = new ServiceController(Service)) {
                Settle(sc);
                if (sc.Status == ServiceControllerStatus.Stopped) sc.Start();
                sc.WaitForStatus(ServiceControllerStatus.Running, TimeSpan.FromSeconds(30));
            }
        }

        static int ServicePid() {
            using (var service = new ManagementObject("Win32_Service.Name='RustDesk'")) {
                service.Get();
                return Convert.ToInt32(service["ProcessId"]);
            }
        }

        bool HasCore(int pid, string role) {
            if (pid == 0) return false;
            try {
                using (var p = Process.GetProcessById(pid)) {
                    return Same(p.MainModule.FileName, exe) && p.Modules.Cast<ProcessModule>().Any(m =>
                        Same(m.FileName, Path.Combine(Root, "librustdesk.dll"))) && !p.HasExited;
                }
            } catch (ArgumentException) { return false; }
              catch (InvalidOperationException) { return false; }
              catch (System.ComponentModel.Win32Exception ex) {
                // A SYSTEM process may deny module enumeration. Require the WMI
                // executable path and role again, and a stable SCM PID below.
                return ex.NativeErrorCode == 5 && Processes(role).Contains(pid);
              }
        }

        public void CheckHealth() {
            int service = 0, server = 0, stable = 0;
            var wait = Stopwatch.StartNew();
            while (wait.Elapsed.TotalSeconds < 35) {
                Thread.Sleep(1000);
                int s = Processes("service").FirstOrDefault(), b = Processes("server").FirstOrDefault();
                if (Running && s == ServicePid() && HasCore(s, "service") && HasCore(b, "server")) {
                    stable = s == service && b == server ? stable + 1 : 1;
                    if (stable >= 3) return;
                } else stable = 0;
                service = s;
                server = b;
            }
            throw new UpdateError("服務或被控端未能穩定載入安裝目錄的核心程式。");
        }

        internal void LaunchDesktop() {
            Process.Start(new ProcessStartInfo(exe) { WorkingDirectory = Root, UseShellExecute = false });
        }
    }
}
