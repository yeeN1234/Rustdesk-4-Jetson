"""The report must count missing markers explicitly and discard nonmetric lines."""
import csv
from pathlib import Path
import tempfile
import unittest

from report import MODES, network_summary, sustained_summary


def artificial():
    for profile in ("Fixed", "Jitter", "Blocked"):
        for mode in MODES:
            for index in range(24):
                lost = profile == "Blocked" and mode == "Fast" and index % 4 == 1
                delay = 0 if lost else 80000 + index * 1000
                level = "NA" if lost else "0.01"
                yield (f"gate round=1 profile={profile} mode={mode} marker={index} "
                       f"ingress_us=8700 delay_us={delay} gain_db={level}\n")
    yield "ignore this unstructured diagnostic line\n"
    yield "test result: ok. 1 passed; 0 failed\n"


class NetworkReport(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.source = self.root / "test.log"
        self.raw = "".join(artificial())

    def test_missing_is_not_zero_latency(self):
        self.source.write_text(self.raw, encoding="utf-16")
        network_summary(self.root, [self.source])
        data = (self.root / "network.csv").read_text("ascii")
        self.assertNotIn("diagnostic", data)
        self.assertIn("1,Blocked,Fast,1,1,8700,0,NA,NA", data)
        with (self.root / "network-summary.csv").open(encoding="ascii", newline="") as f:
            rows = list(csv.DictReader(f))
        self.assertEqual(len(rows), 20)
        def get(profile, mode, markers):
            return next(r for r in rows if (r["profile"], r["mode"], r["markers"]) ==
                        (profile, mode, markers))
        stalled = get("Blocked", "Fast", "targeted")
        self.assertEqual((stalled["sent"], stalled["detected"], stalled["p50_ms"]), ("6", "0", "NA"))
        self.assertEqual(get("Blocked", "Fast", "all")["detected"], "18")
        steady = get("Fixed", "Previous", "all")
        self.assertEqual((steady["p50_ms"], steady["p95_ms"]), ("91.0", "102.0"))

    def test_reject_incomplete_or_invalid_metrics(self):
        for text in [self.raw.replace("ok. 1 passed", "FAILED"),
                     self.raw.replace("marker=1 ", "marker=0 ", 1),
                     self.raw.replace("delay_us=0 ", "delay_us=7 ", 1),
                     self.raw.replace("ingress_us=8700 ", "", 1),
                     self.raw.replace("round=1 ", "round=2 ", 1)]:
            self.source.write_text(text, encoding="ascii")
            with self.assertRaises(ValueError):
                network_summary(self.root, [self.source])

    def test_reject_duplicate_round(self):
        self.source.write_text(self.raw, encoding="ascii")
        with self.assertRaises(ValueError):
            network_summary(self.root, [self.source, self.source])


class SustainedReport(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.path = self.root / "probe.log"
        self.detail = ("extreme end_s=360 min_main_db=-3.345 min_aux_db=-10.123 "
                       "min_power_db=-3.245 max_abs_hz=2.300\n")
        self.payload = "route=Mixed steady_duration_s=1800\nignore this private detail\n"
        for end in range(10, 1801, 10):
            lost = int(end == 360)
            if lost:
                self.payload += self.detail
            self.payload += (
                f"steady end_s={end} windows=500 main_db=0.001 aux_db=-5.999 "
                f"main_p05_db=0.000 aux_p05_db=-6.010 dips={lost} power_db=0.007 "
                f"power_p05_db=0.006 freq_p95_hz=0.008 losses={lost} shifted=0\n"
            )
        self.payload += "test result: ok. 1 passed; 0 failed\n"

    def test_steady_bins_and_minima(self):
        self.path.write_text(self.payload, encoding="utf-16")
        sustained_summary(self.root, [self.path])
        ordinary = (self.root / "steady.csv").read_text("ascii")
        marked = (self.root / "steady-extremes.csv").read_text("ascii")
        self.assertEqual(len(ordinary.splitlines()), 181)
        self.assertEqual(marked.splitlines()[1:], ["Mixed,1,360,-3.345,-10.123,-3.245,2.300"])
        self.assertNotIn("private", ordinary + marked)

    def test_detect_incomplete_or_misplaced_minima(self):
        for detail in ("", self.detail * 2, self.detail.replace("360", "350"),
                       self.detail.replace("2.300", "2.300extra")):
            self.path.write_text(self.payload.replace(self.detail, detail), encoding="ascii")
            with self.assertRaisesRegex(ValueError, "sustained extremes"):
                sustained_summary(self.root, [self.path])

    def test_stable_run_clears_previous_minima(self):
        self.path.write_text(self.payload, encoding="utf-8")
        sustained_summary(self.root, [self.path])
        stable = self.payload.replace(self.detail, "").replace("dips=1", "dips=0").replace(
            "losses=1", "losses=0")
        self.path.write_text(stable, encoding="utf-8")
        sustained_summary(self.root, [self.path])
        marked = (self.root / "steady-extremes.csv").read_text("ascii")
        self.assertEqual(len(marked.splitlines()), 1)


if __name__ == "__main__":
    unittest.main()
