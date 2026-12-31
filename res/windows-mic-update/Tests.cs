#if TEST
using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Security.Cryptography;

namespace RdUpdate
{
    // Build separately from the GUI entry point. No service or registry calls.
    internal static class Tests
    {
        const string PreviousDate = "2026-01-01 00:00";
        static readonly string[] Replaced = { "RustDesk.exe", "librustdesk.dll", @"data\app.so" };
        static readonly string[] Retained = { "WindowInjection.dll", "rustdesk-ios-chat-input.on", @"data\local.dat" };
        static readonly string[] Settings = { "RustDesk.toml", "RustDesk2.toml", @"peers\example.toml" };
        static readonly Dictionary<string, string> Payload =
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);

        static void Require(bool condition, string reason)
        {
            if (!condition) throw new InvalidOperationException(reason);
        }

        static string Digest(Stream source)
        {
            using (var sha = SHA256.Create())
                return Convert.ToBase64String(sha.ComputeHash(source));
        }

        static void ReadPayload()
        {
            using (var stream = typeof(Tests).Assembly.GetManifestResourceStream("payload.zip"))
            using (var zip = new ZipArchive(stream, ZipArchiveMode.Read))
            {
                foreach (var entry in zip.Entries)
                {
                    if (entry.Name.Length == 0) continue;
                    var path = entry.FullName.Substring(entry.FullName.IndexOf('/') + 1).Replace('/', '\\');
                    using (var file = entry.Open()) Payload.Add(path, Digest(file));
                }
            }
            Require(Payload.Count == 91 && Replaced.All(Payload.ContainsKey), "Unexpected release payload");
        }

        sealed class Fixture : IHost, IDisposable
        {
            const string FolderPrefix = "rd \u6e2c\u8a66 ";
            readonly string folder;
            readonly string[] configs;
            public string Root { get; private set; }
            public string BuildDate { get; set; }
            public bool Running { get; private set; }
            public IEnumerable<string> ConfigRoots { get { return configs; } }
            internal int Starts, Stops, Checks;
            internal bool FailHealth;

            public Fixture(bool running)
            {
                folder = Path.Combine(Path.GetTempPath(), FolderPrefix + Guid.NewGuid().ToString("N"));
                Root = Path.Combine(folder, "RustDesk");
                configs = new[] { Path.Combine(folder, "user", "config"), Path.Combine(folder, "service", "config") };
                BuildDate = PreviousDate;
                Running = running;
                foreach (var path in Replaced.Concat(Retained)) Write(Root, path, "original " + path);
                for (int i = 0; i < configs.Length; i++)
                    foreach (var path in Settings) Write(configs[i], path, "fixture " + i + " " + path);
            }

            static void Write(string root, string relative, string value)
            {
                string path = Path.Combine(root, relative);
                Directory.CreateDirectory(Path.GetDirectoryName(path));
                File.WriteAllText(path, value);
            }

            public void Stop() { Stops++; Running = false; }
            public void Start() { Starts++; Running = true; }
            public void CheckHealth()
            {
                Require(Running, "Health checked while stopped");
                Checks++;
                if (!FailHealth) return;
                FailHealth = false;
                throw new InvalidOperationException("Simulated startup failure");
            }

            public Engine NewEngine() { return new Engine(this, delegate(string text, int percent) { }); }

            public void CheckRetained()
            {
                foreach (var path in Retained)
                    Require(File.ReadAllText(Path.Combine(Root, path)) == "original " + path, "Extra file changed");
                for (int i = 0; i < configs.Length; i++)
                {
                    Require(Directory.GetFiles(configs[i], "*", SearchOption.AllDirectories).Length == Settings.Length,
                        "Configuration file set changed");
                    foreach (var path in Settings)
                        Require(File.ReadAllText(Path.Combine(configs[i], path)) == "fixture " + i + " " + path,
                            "Configuration content changed");
                }
            }

            public void CheckBackup(string backup)
            {
                foreach (var path in Replaced)
                    Require(File.ReadAllText(Path.Combine(backup, "app", path)) == "original " + path,
                        "Application backup missing or invalid");
                var copies = Directory.GetFiles(Path.Combine(backup, "config"), "*.toml", SearchOption.AllDirectories)
                    .Select(File.ReadAllText).ToArray();
                for (int i = 0; i < configs.Length; i++)
                    foreach (var path in Settings)
                        Require(copies.Contains("fixture " + i + " " + path), "Missing configuration backup");
            }

            public void CheckInstalled()
            {
                Require(Running && BuildDate == Build.Date && Starts > 0 && Checks > 0,
                    "Updated service or build metadata invalid");
                foreach (var file in Payload)
                    using (var stream = File.OpenRead(Path.Combine(Root, file.Key)))
                        Require(Digest(stream) == file.Value, "Updated file mismatch: " + file.Key);
                CheckRetained();
            }

            public void CheckOriginal(bool running)
            {
                Require(Running == running && BuildDate == PreviousDate, "Previous service or metadata not restored");
                foreach (string path in Replaced)
                    Require(File.ReadAllText(Path.Combine(Root, path)) == "original " + path, "Previous file not restored");
                foreach (string path in Payload.Keys.Except(Replaced, StringComparer.OrdinalIgnoreCase))
                    Require(!File.Exists(Path.Combine(Root, path)), "New payload file survived rollback");
                CheckRetained();
            }

            public void Dispose()
            {
                string temp = Path.GetFullPath(Path.GetTempPath()).TrimEnd('\\') + "\\";
                string full = Path.GetFullPath(folder);
                Require(full.StartsWith(temp + FolderPrefix, StringComparison.OrdinalIgnoreCase) &&
                    Path.GetDirectoryName(full).TrimEnd('\\') == temp.TrimEnd('\\') &&
                    (File.GetAttributes(full) & FileAttributes.ReparsePoint) == 0, "Unexpected fixture location");
                Directory.Delete(full, true);
            }
        }

        static void ExpectFailure(Engine engine)
        {
            try { engine.Run(); }
            catch (Exception) { return; }
            throw new InvalidOperationException("Update should have failed");
        }

        static void Update(bool running)
        {
            using (var fixture = new Fixture(running))
            {
                var engine = fixture.NewEngine();
                Require(engine.Run(), "No update performed");
                Require(!running || fixture.Stops > 0, "Service not stopped for update");
                fixture.CheckInstalled();
                fixture.CheckBackup(engine.Backup);
                int starts = fixture.Starts, stops = fixture.Stops;
                Require(!fixture.NewEngine().Run(), "Repeated update did not skip");
                Require(fixture.Starts == starts && fixture.Stops == stops, "Repeated update cycled service");
                fixture.CheckInstalled();
                fixture.CheckBackup(engine.Backup);
            }
        }

        static void Rollback(bool running)
        {
            using (var fixture = new Fixture(running))
            {
                fixture.FailHealth = true;
                ExpectFailure(fixture.NewEngine());
                Require(!fixture.FailHealth && fixture.Starts > 0, "Health failure not exercised");
                fixture.CheckOriginal(running);
            }
        }

        static void LockedFile()
        {
            using (var fixture = new Fixture(true))
            {
                using (File.Open(Path.Combine(fixture.Root, @"data\app.so"), FileMode.Open, FileAccess.Read, FileShare.None))
                    ExpectFailure(fixture.NewEngine());
                fixture.CheckOriginal(true);
                Require(fixture.Stops == 0, "Service stopped despite a locked program file");
            }
        }

        static void BadInput()
        {
            foreach (string name in new[] { "wrong/file", Build.Prefix + "../x", Build.Prefix + "file:stream",
                    Build.Prefix + "data/../../config", Build.Prefix + @"C:\path" })
            {
                try { Engine.RelativeName(name); }
                catch (UpdateError) { continue; }
                throw new InvalidOperationException("Unexpected path allowed");
            }
            Require(WindowsHost.ParseImage(@"""C:\Program Files\RustDesk\RustDesk.exe"" --service")
                == @"C:\Program Files\RustDesk\RustDesk.exe", "Installed service path parsing failed");
            try { Engine.CheckArchive(new MemoryStream(new byte[256])); }
            catch (UpdateError) { return; }
            throw new InvalidOperationException("Broken archive accepted");
        }

        static void MidWriteFailure()
        {
            using (var fixture = new Fixture(true))
            {
                bool injected = false;
                var engine = new Engine(fixture, delegate(string phase, int percent) {
                    if (!injected && percent >= 60) {
                        injected = true;
                        throw new IOException("Interrupted write");
                    }
                });
                ExpectFailure(engine);
                Require(injected && engine.RolledBack && !engine.RecoveryFailed, "Write failure not recovered");
                fixture.CheckOriginal(true);
                fixture.CheckBackup(engine.Backup);
            }
        }

        static void LockedConfiguration()
        {
            using (var fixture = new Fixture(true))
            {
                var engine = fixture.NewEngine();
                using (File.Open(Path.Combine(fixture.ConfigRoots.First(), "RustDesk.toml"),
                                 FileMode.Open, FileAccess.Read, FileShare.None))
                    ExpectFailure(engine);
                Require(fixture.Stops > 0 && engine.RolledBack, "Expected backup failure and restart");
                fixture.CheckOriginal(true);
            }
        }

        public static int Main(string[] args)
        {
            try
            {
#if MOBILE
                if (args.Length == 2 && args[0] == "--isolated-companion")
                    return MobileTests.RunCompanion(args[1]);
                MobileTests.Run();
#endif
                ReadPayload();
                BadInput();
                Update(true);
                Update(false);
                Rollback(true);
                Rollback(false);
                LockedFile();
                LockedConfiguration();
                MidWriteFailure();
                Console.WriteLine("PASS: embedded files, backup, repeat, running/stopped, failed health, locked files, settings, mid-write, invalid input");
                return 0;
            }
            catch (Exception e)
            {
                Console.Error.WriteLine(e);
                return 1;
            }
        }
    }
}
#endif
