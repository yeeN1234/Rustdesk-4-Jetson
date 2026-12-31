#if TEST && MOBILE
using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Windows.Forms;

namespace RdUpdate {
    internal static class MobileTests {
        static void Check(bool ok, string reason) {
            if (!ok) throw new InvalidOperationException(reason);
        }

        static string Hash(byte[] bytes) {
            using (var h = SHA256.Create()) return BitConverter.ToString(h.ComputeHash(bytes)).Replace("-", "");
        }

        // Minimal synthetic LocalBasePath test fixture. Not a real shell link.
        static byte[] LinkBytes(string target) {
            var bytes = Encoding.Default.GetBytes(target + "\0");
            var fixture = new byte[0x4e + 28 + bytes.Length];
            fixture[0] = 0x4c;
            fixture[20] = 0x9f;
            fixture[0x4e + 16] = 28;
            Buffer.BlockCopy(bytes, 0, fixture, 0x4e + 28, bytes.Length);
            return fixture;
        }

        static void VerifyFiles(string folder, string scenario) {
            var dir = Directory.CreateDirectory(Path.Combine(folder, scenario)).FullName;
            var app = Directory.CreateDirectory(Path.Combine(dir, "companion")).FullName;
            var exe = Path.Combine(app, "RustDeskInputStatus.exe");
            var link = Path.Combine(dir, MobileMigration.Link);
            var backup = Path.Combine(app, MobileMigration.Link + ".backup");
            var exeData = Encoding.ASCII.GetBytes("old fixture");
            var linkData = LinkBytes(scenario == "wrong-target" ? exe + ".other" : exe);
            string exeHash = Hash(exeData), linkHash = Hash(linkData);
            if (scenario == "changed-helper") exeData[0]++;
            if (scenario == "changed-link") linkData[0]++;
            File.WriteAllBytes(exe, exeData);
            File.WriteAllBytes(link, linkData);
            if (scenario == "collision") File.WriteAllText(backup, "do not overwrite");
            int stops = 0, checks = 0;
            Func<bool> ready = () => {
                checks++;
                return scenario != "no-tray" && !(scenario == "lost-tray" && checks == 2);
            };
            Func<bool> stop = () => {
                stops++;
                Check(!File.Exists(link) && File.Exists(backup), "Stopped before saving backup");
                if (scenario == "stop-error") throw new IOException();
                if (scenario == "rollback-collision") {
                    File.WriteAllText(link, "replacement");
                    return false;
                }
                return scenario != "wrong-session";
            };
            using (var locked = scenario == "locked" ? File.Open(link, FileMode.Open,
                    FileAccess.Read, FileShare.None) : null) {
                string warning;
                try { warning = MobileMigration.Transfer(exe, link, exeHash, linkHash, ready, stop); }
                catch (UpdateError) {
                    Check(scenario == "changed-helper", "Unexpected authorization failure");
                    warning = "skip";
                }
                Check((warning == null) == (scenario == "ok"), "Incorrect result for " + scenario);
                if (scenario == "rollback-collision") {
                    Check(stops == 1 && warning.Contains(backup) && File.ReadAllText(link) == "replacement" &&
                        File.ReadAllBytes(backup).SequenceEqual(linkData), "Recovery overwrote another entry");
                    return;
                }
            }
            Check(stops == (new[] { "ok", "stop-error", "wrong-session" }.Contains(scenario) ? 1 : 0),
                "Incorrect stop count for " + scenario);
            Check(File.ReadAllBytes(exe).SequenceEqual(exeData), "Helper was changed");
            Check(File.ReadAllBytes(scenario == "ok" ? backup : link).SequenceEqual(linkData), "Shortcut was changed");
            Check(File.Exists(link) == (scenario != "ok"), "Incorrect startup entry");
            if (scenario == "collision")
                Check(File.ReadAllText(backup) == "do not overwrite", "Backup overwritten");
            else Check(File.Exists(backup) == (scenario == "ok"), "Unexpected backup for " + scenario);
        }

        const string Prefix = "Nexus.IsolatedCompanion.";
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);

        internal static int RunCompanion(string title) {
            if (!title.StartsWith(Prefix, StringComparison.Ordinal)) return 1;
            var window = new NativeWindow();
            window.CreateHandle(new CreateParams { Parent = new IntPtr(-3), Caption = title });
            var timer = new System.Windows.Forms.Timer { Interval = 10000 };
            timer.Tick += delegate { Application.ExitThread(); };
            timer.Start();
            Application.Run();
            timer.Dispose();
            window.DestroyHandle();
            return 0;
        }

        static void VerifyCompanion() {
            var title = Prefix + Guid.NewGuid().ToString("N");
            var exe = Assembly.GetExecutingAssembly().Location;
            using (var child = Process.Start(new ProcessStartInfo(exe, "--isolated-companion " + title) {
                UseShellExecute = false, CreateNoWindow = true })) {
                var wait = Stopwatch.StartNew();
                while (FindWindowEx(new IntPtr(-3), IntPtr.Zero, null, title) == IntPtr.Zero) {
                    Check(wait.Elapsed.TotalSeconds < 5 && !child.HasExited, "Test companion did not start");
                    Thread.Sleep(25);
                }
                Check(!MobileMigration.StopCompanion(exe + ".other", title) && !child.HasExited,
                    "A mismatched image was closed");
                Check(MobileMigration.StopCompanion(exe, title) && child.HasExited && child.ExitCode == 0,
                    "Isolated test companion did not close cleanly");
            }
        }

        internal static void Run() {
            var parent = Path.GetFullPath(Path.GetTempPath()).TrimEnd('\\');
            var leaf = "NexusMobileChecks-" + Guid.NewGuid().ToString("N");
            var folder = Path.Combine(parent, leaf);
            Engine.NoLinks(folder);
            Check(!Directory.Exists(folder), "Fixture path in use");
            Directory.CreateDirectory(folder);
            try {
                foreach (var scenario in new[] { "ok", "wrong-target", "changed-link", "changed-helper",
                    "collision", "no-tray", "lost-tray", "stop-error", "wrong-session", "locked",
                    "rollback-collision" })
                    VerifyFiles(folder, scenario);
                VerifyCompanion();
            } finally {
                Engine.NoLinks(folder);
                Check(Path.GetFullPath(folder) == Path.Combine(parent, leaf), "Unexpected fixture path");
                Directory.Delete(folder, true);
            }
            Console.WriteLine("PASS: 11 isolated startup migrations, mismatched process, clean companion exit");
        }
    }
}
#endif
