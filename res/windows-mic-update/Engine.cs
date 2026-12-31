using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Reflection;
using System.Security.AccessControl;
using System.Security.Cryptography;
using System.Security.Principal;

namespace RdUpdate {
    internal interface IHost {
        string Root { get; }
        string BuildDate { get; set; }
        bool Running { get; }
        IEnumerable<string> ConfigRoots { get; }
        void Stop();
        void Start();
        void CheckHealth();
    }

    internal sealed class UpdateError : Exception {
        internal UpdateError(string reason) : base(reason) { }
    }

    internal sealed class Engine {
        readonly IHost host;
        readonly Action<string, int> progress;
        internal string Backup { get; private set; }
        internal string Phase { get; private set; }
        internal bool RolledBack { get; private set; }
        internal bool RecoveryFailed { get; private set; }

        internal Engine(IHost host, Action<string,int> progress) {
            this.host = host;
            this.progress = progress;
        }

        void Step(string phase, int value) {
            Phase = phase;
            progress(phase, value);
        }

        internal static void Require(bool ok, string message) {
            if (!ok) throw new UpdateError(message);
        }

        static string Digest(Stream input) {
            using (var sha = SHA256.Create())
                return BitConverter.ToString(sha.ComputeHash(input)).Replace("-", "");
        }

        static string DigestFile(string path) {
            using (var input = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read))
                return Digest(input);
        }

        internal static void NoLinks(string path) {
            var full = Path.GetFullPath(path);
            Require(!full.StartsWith(@"\\", StringComparison.Ordinal), "不支援網路磁碟中的安裝或設定資料夾。");
            for (var part = full; part != null; part = Path.GetDirectoryName(part)) {
                try {
                    Require((File.GetAttributes(part) & FileAttributes.ReparsePoint) == 0,
                        "安裝或設定路徑含有連結，已停止以免寫入其他位置。");
                } catch (FileNotFoundException) {
                } catch (DirectoryNotFoundException) {
                }
            }
        }

        sealed class Item {
            internal ZipArchiveEntry Entry;
            internal string Name, Target, Digest, OldDigest, Save;
        }

        internal static string RelativeName(string name) {
            Require(name.StartsWith(Build.Prefix, StringComparison.Ordinal), "套件的目錄格式不符。");
            var rel = name.Substring(Build.Prefix.Length);
            Require(!rel.Contains("\\") && rel.Split('/').All(p =>
                p.Length > 0 && p != "." && p != ".." && !p.EndsWith(" ") &&
                !p.EndsWith(".") && p.IndexOfAny(Path.GetInvalidFileNameChars()) < 0),
                "套件包含無效路徑。");
            return rel.Replace('/', '\\');
        }

        internal static void CheckArchive(Stream input) {
            Require(input != null && Digest(input) == Build.Sha256, "內嵌套件驗證失敗，請重新取得完整更新檔。");
            input.Position = 0;
        }

        List<Item> Inspect(ZipArchive zip) {
            var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var files = new List<Item>();
            foreach (var entry in zip.Entries) {
                string name = RelativeName(entry.FullName);
                Require(seen.Add(name), "套件有重複檔案。");
                string path = Path.Combine(host.Root, name);
                NoLinks(path);
                Require(!Directory.Exists(path), "安裝目錄內有同名資料夾。");
                var windows = host as WindowsHost;
                if (windows != null) windows.CheckTarget(path);
                var file = new Item { Entry = entry, Name = name, Target = path };
                using (var input = entry.Open()) file.Digest = Digest(input);
                if (File.Exists(path)) file.OldDigest = DigestFile(path);
                files.Add(file);
            }
            Require(files.Count == Build.Count && seen.Contains("rustdesk.exe") &&
                    seen.Contains("librustdesk.dll") && seen.Contains(@"data\app.so"),
                    "更新套件缺少執行檔或介面元件。");
            return files;
        }

        internal void Preflight() {
            using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("payload.zip")) {
                CheckArchive(stream);
                using (var zip = new ZipArchive(stream, ZipArchiveMode.Read)) Inspect(zip);
            }
        }

        static string PrivateDirectory(string parent) {
            NoLinks(parent);
            var acl = new DirectorySecurity();
            acl.SetAccessRuleProtection(true, false);
            var allowed = new List<SecurityIdentifier> {
                new SecurityIdentifier(WellKnownSidType.BuiltinAdministratorsSid, null),
                new SecurityIdentifier(WellKnownSidType.LocalSystemSid, null)
            };
#if TEST
            allowed.Add(WindowsIdentity.GetCurrent().User);
#endif
            foreach (var sid in allowed) {
                acl.AddAccessRule(new FileSystemAccessRule(sid, FileSystemRights.FullControl,
                    InheritanceFlags.ContainerInherit | InheritanceFlags.ObjectInherit,
                    PropagationFlags.None, AccessControlType.Allow));
            }
            string path = Path.Combine(parent, "RustDesk-Backup-" + DateTime.Now.ToString("yyyyMMdd-HHmmss")
                + "-" + Guid.NewGuid().ToString("N").Substring(0, 12));
            Require(!Directory.Exists(path), "備份名稱衝突。");
            Directory.CreateDirectory(path, acl);
            NoLinks(path);
            return path;
        }

        static string CopyNew(string source, string dest) {
            Directory.CreateDirectory(Path.GetDirectoryName(dest));
            using (var input = new FileStream(source, FileMode.Open, FileAccess.Read, FileShare.Read))
            using (var output = new FileStream(dest, FileMode.CreateNew, FileAccess.Write, FileShare.None)) {
                input.CopyTo(output);
                output.Flush(true);
            }
            string digest = DigestFile(dest);
            Require(digest == DigestFile(source), "原始資料發生變更或備份驗證失敗。");
            return digest;
        }

        static void SaveConfig(string source, string dest) {
            NoLinks(source);
            Directory.CreateDirectory(dest);
            foreach (var file in Directory.EnumerateFiles(source)) {
                NoLinks(file);
                CopyNew(file, Path.Combine(dest, Path.GetFileName(file)));
            }
            foreach (var child in Directory.EnumerateDirectories(source))
                SaveConfig(child, Path.Combine(dest, Path.GetFileName(child)));
        }

        void Snapshot(List<Item> files, string oldDate, bool wasRunning) {
            // Back up only local data. Never include settings in the distributable.
            Backup = PrivateDirectory(host.Root);
            var manifest = new List<string> {
                "RustDesk Windows backup", "BuildDate=" + (oldDate ?? "(absent)"),
                "Running=" + wasRunning, "Payload=" + Build.Sha256
            };
            int index = 0;
            foreach (string root in host.ConfigRoots.Distinct(StringComparer.OrdinalIgnoreCase)) {
                string slot = (++index).ToString("00");
                NoLinks(root);
                if (!Directory.Exists(root)) continue;
                SaveConfig(root, Path.Combine(Backup, "config", slot));
                manifest.Add("config\\" + slot + " = " + root);
            }
            foreach (var f in files) {
                f.Save = Path.Combine(Backup, "app", f.Name);
                if (f.OldDigest != null) {
                    Require(CopyNew(f.Target, f.Save) == f.OldDigest, "應用程式在備份期間已變更。");
                    File.SetLastWriteTimeUtc(f.Save, File.GetLastWriteTimeUtc(f.Target));
                }
                manifest.Add((f.OldDigest ?? "NEW") + "  " + f.Name);
            }
            File.WriteAllLines(Path.Combine(Backup, "backup.txt"), manifest);
        }

        // Create alongside the destination so new files inherit the application ACL,
        // not the restricted ACL protecting the configuration snapshot.
        static void WriteVerified(Item file, bool undo) {
            NoLinks(file.Target);
            string folder = Path.GetDirectoryName(file.Target);
            Directory.CreateDirectory(folder);
            string tmp = Path.Combine(folder, ".rd-" + Guid.NewGuid().ToString("N") + ".tmp");
            try {
                using (Stream src = undo ? File.OpenRead(file.Save) : file.Entry.Open())
                using (var dst = new FileStream(tmp, FileMode.CreateNew, FileAccess.Write, FileShare.None)) {
                    src.CopyTo(dst);
                    dst.Flush(true);
                }
                Require(DigestFile(tmp) == (undo ? file.OldDigest : file.Digest), "檔案寫入驗證失敗。");
                if (undo) File.SetLastWriteTimeUtc(tmp, File.GetLastWriteTimeUtc(file.Save));
                if (File.Exists(file.Target)) File.Replace(tmp, file.Target, null);
                else File.Move(tmp, file.Target);
            } finally {
                if (File.Exists(tmp)) File.Delete(tmp);
            }
        }

        static void Restore(Item file) {
            NoLinks(file.Target);
            var actual = File.Exists(file.Target) ? DigestFile(file.Target) : null;
            if (actual == file.OldDigest) return;
            if (file.OldDigest == null) {
                Require(actual == file.Digest, "新增的檔案已被外部修改。");
                File.Delete(file.Target);
            } else {
                WriteVerified(file, true);
                Require(DigestFile(file.Target) == file.OldDigest, "無法驗證回復的檔案。");
            }
        }

        internal bool Run() {
            Step("核對更新檔與安裝位置", 5);
            using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("payload.zip")) {
                CheckArchive(stream);
                using (var zip = new ZipArchive(stream, ZipArchiveMode.Read)) {
                    var files = Inspect(zip);
                    var changed = files.Where(f => f.OldDigest != f.Digest).ToList();
                    string previous = host.BuildDate;
                    bool running = host.Running;
                    bool updateDate = previous != Build.Date;
                    if (changed.Count == 0 && !updateDate && running) {
                        Step("確認目前的服務", 94);
                        host.CheckHealth();
                        return false;
                    }
                    long oldSize = files.Where(f => f.OldDigest != null).Sum(f => new FileInfo(f.Target).Length);
                    long extra = changed.Sum(f => f.Entry.Length);
                    Require(new DriveInfo(Path.GetPathRoot(host.Root)).AvailableFreeSpace >= oldSize + extra,
                        "磁碟空間不足，無法備份及更新。");
                    var writes = new List<Item>();
                    bool dateTouched = false, started = false;
                    try {
                        Step("停止這份安裝的 RustDesk 服務與視窗", 14);
                        host.Stop();
                        Step("備份原始檔案與設定，逐檔核對", 24);
                        Snapshot(files, previous, running);
#if P04
                        Step("更新 RustDesk Nexus 遠端桌面與音訊元件", 41);
#else
                        Step("更新 RustDesk 程式與音訊元件", 41);
#endif
                        foreach (var f in changed) {
                            Require((File.Exists(f.Target) ? DigestFile(f.Target) : null) == f.OldDigest,
                                "更新期間有其他程式改動安裝檔。");
                            writes.Add(f);
                            WriteVerified(f, false);
                            progress(Phase, 41 + 32 * writes.Count / changed.Count);
                        }
                        Step("核對所有安裝檔案", 75);
                        foreach (var f in files)
                            Require(DigestFile(f.Target) == f.Digest, "更新後的檔案與套件不一致。");
                        if (updateDate) {
                            dateTouched = true;
                            host.BuildDate = Build.Date;
                            Require(host.BuildDate == Build.Date, "版本紀錄無法更新。");
                        }
                        Step("重新啟動原本的 RustDesk 服務", 86);
                        started = true;
                        host.Start();
                        Step("檢查服務與被控端核心", 94);
                        host.CheckHealth();
                        return true;
                    } catch {
                        progress("更新未完成，正在回復原本版本", 25);
                        try {
                            if (started) host.Stop();
                            bool failed = false;
                            foreach (var f in writes.AsEnumerable().Reverse()) {
                                try { Restore(f); } catch { failed = true; }
                            }
                            if (dateTouched) {
                                try { host.BuildDate = previous; } catch { failed = true; }
                            }
                            // Never start a mixed set of binaries if restoration failed.
                            Require(!failed, "有檔案無法還原。");
                            if (running) {
                                host.Start();
                                host.CheckHealth();
                            }
                            RolledBack = true;
                        } catch { RecoveryFailed = true; }
                        throw;
                    }
                }
            }
        }
    }
}
