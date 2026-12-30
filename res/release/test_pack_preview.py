"""Keep the reviewed offline archive local, reproducible and narrowly scoped."""
import json
import tempfile
import unittest
from io import BytesIO
from pathlib import Path
from unittest.mock import patch
from zipfile import ZipFile

import pack_preview as pack


def continuous_run():
    summary = ["mode,trial,end_s,windows,main_db,aux_db,main_p05_db,aux_p05_db,tone_dips,"
               "power_db,power_p05_db,freq_p95_hz,power_losses,pitch_deviations"]
    for trial, mode in enumerate(("Fast", "Mixed", "Previous", "Compatible"), 1):
        for end in range(10, 1801, 10):
            dip = int(mode == "Mixed" and end == 80)
            summary.append(f"{mode},{trial},{end},500,0.03,-5.99,0.02,-6.00,{dip},0.03,0.02,0.03,0,0")
    events = ("mode,trial,end_s,min_main_db,min_aux_db,min_power_db,max_abs_hz\n"
              "Mixed,2,80,-3.50,-9.46,-1.42,0.789\n")
    return "\n".join(summary), events


class PackageTests(unittest.TestCase):
    def test_download_names_match_the_nexus_draft(self):
        for name in [*pack.BINARY, pack.NOTES, pack.EVIDENCE]:
            self.assertTrue(name.startswith("rustdesk-nexus-"))
            pack.check_link("index.html", name)
        with self.assertRaises(ValueError):
            pack.check_link("index.html", "Field-validation.zip")

    def test_long_observations_are_complete(self):
        summary, events = continuous_run()
        pack.check_steady(summary, events)
        for data in (summary.rsplit("\n", 1)[0], summary.replace("Fast,1,10,", "Fast,1,20,"),
                     summary.replace("500,", "499,", 1), summary.replace("0.03,", "NA,", 1),
                     summary.replace("Mixed,2", "Mixed,3"), summary.replace("500,", "400,0,", 1)):
            with self.assertRaises(ValueError):
                pack.check_steady(data, events)

    def test_long_observations_match_events(self):
        summary, events = continuous_run()
        for data in (events.splitlines()[0], events.replace("80,", "90,"),
                     events.replace("Mixed,2", "Mixed,1"), events + events.splitlines()[1],
                     events.replace("-1.42", "unknown")):
            with self.assertRaises(ValueError):
                pack.check_steady(summary, data)

    def test_links_stay_in_package(self):
        for link in ("../index.html#results", "windows.html", "https://example.org/guide"):
            pack.check_link("guide/driver.html", link)
        for link in ("../developer/internal.zip", "file:///example", "../../../index.html",
                     "http://example.org/", "//example.org/", "https://a@example.org", "/index.html"):
            with self.subTest(link=link), self.assertRaises(ValueError):
                pack.check_link("guide/driver.html", link)

    def test_normalized_roundtrip(self):
        files = {"guide/a.html": b"first", "b.zip": b"second"}
        data = pack.archive(files)
        self.assertEqual(data, pack.archive(dict(reversed(list(files.items())))))
        with ZipFile(BytesIO(data)) as z:
            self.assertEqual(z.namelist(), sorted(files))
            self.assertEqual(z.read("b.zip"), b"second")

    def test_no_logs_devices_keys_or_extra_paths(self):
        for name in ("data/other.csv", "data/audio.wav", "data/../README.txt", "internal.log",
                     "driver.sys", "res/release/debug.key", "C:/build.txt", "docs/extra.txt"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                pack.inspect_evidence(pack.archive({name: b"not part of the report"}))
        for sample in (b"binary\0", b"D:/" + b"Users/" + b"example/test", b"-----BEGIN " + b"TEST PRIVATE KEY"):
            with self.subTest(sample=sample[:4]), self.assertRaises(ValueError):
                pack.text_file(sample, "guide/mic.html")

    def test_only_reviewed_files_and_checksums(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder).resolve()
            (root / "guide").mkdir()
            blob = b"local-only binary fixture"
            known = {name: pack.digest(blob) for name in pack.BINARY}
            downloads = "".join(f'<a download href="{f}">test</a>' for f in [*known, pack.EVIDENCE])
            report = {"scope": "local-structural-inspection-only", "builds": []}
            measurements = {f"data/{n}.csv": b"mode,sent\nFast,48\n" for n in pack.MEASUREMENTS}
            summary, events = continuous_run()
            for tag in ("", "-r12"):
                measurements[f"data/steady-30min{tag}.csv"] = summary.encode()
                measurements[f"data/steady-extremes-30min{tag}.csv"] = events.encode()
            measurements["data/builds.json"] = json.dumps(report).encode()
            generic = dict.fromkeys(pack.FILES, b"<p>Guide</p>")
            generic[pack.METER] = (pack.ROOT / "res/audio-lab" / pack.METER).read_text(encoding="utf-8").encode()
            generic.update({"index.html": downloads.encode(), pack.NOTES: b"notes",
                            pack.EVIDENCE: pack.archive(measurements), "old.exe": b"old"})
            for file, sha in known.items():
                generic[file] = blob
                generic[file + ".sha256"] = f"{sha}  {file}\n".encode()
            for name, data in generic.items():
                (root / name).write_bytes(data)
            sums = "".join(f"{pack.digest(b)}  {n}\n" for n, b in generic.items())
            (root / pack.SUMS).write_bytes(sums.encode())
            with patch.object(pack, "BINARY", known), patch.object(pack, "preview_notes", return_value="notes"):
                included = pack.reviewed(root)
                self.assertNotIn("old.exe", included)
                self.assertNotIn(b"old.exe", included[pack.SUMS])
                self.assertEqual(len(included), 17)
                self.assertIn(pack.METER, included)
                (root / "index.html").write_bytes(b"<p>modified</p>")
                with self.assertRaisesRegex(ValueError, "Checksum failed"):
                    pack.reviewed(root)
                (root / "index.html").write_bytes(generic["index.html"])
                tampered = b"<p>different tool</p>"
                (root / pack.METER).write_bytes(tampered)
                (root / pack.SUMS).write_bytes(
                    sums.replace(pack.digest(generic[pack.METER]), pack.digest(tampered)).encode())
                with self.assertRaisesRegex(ValueError, "Measurement tool differs"):
                    pack.reviewed(root)


if __name__ == "__main__":
    unittest.main()
