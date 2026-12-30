import unittest

from compare_jetson import normalized, summarize


class JetsonComparison(unittest.TestCase):
    def setUp(self):
        self.rows = [
            dict(模式="固定偏移", 階段=phase, 輪次=trial, 來源秒=i, 繪製=60, 實見=v,
                 未見=60 - v, **{"實見≤32": int(v <= 32), "實見≤38": int(v <= 38), "ignored": "omit"})
            for phase in ("前測", "後測") for trial in (1, 2)
            for i, v in enumerate((32, 43, 24) if phase == "前測" else (36, 40, 38), 1)
        ]

    def test_threshold_is_inclusive_and_trials_are_separate(self):
        rows = normalized(reversed(self.rows), "0.4.1.4", "0.4.1.5", seconds=3)
        self.assertEqual(len(rows), 12)
        self.assertEqual(rows[0], ("fixed", "0.4.1.4", 1, 1, 60, 32))
        self.assertNotIn("omit", str(rows))
        a, b = summarize(rows, 32)
        self.assertEqual(a[4:], (24, 4, 1))
        self.assertEqual(b[4:], (36, 0, 0))
        self.assertEqual(list(summarize(rows, 38))[1][-2:], (4, 1))
        self.assertEqual(next(summarize(rows, 60))[-1], 3)

    def test_missing_duplicate_and_inconsistent_samples(self):
        for invalid in (self.rows[:-1], self.rows[3:], self.rows[6:], self.rows + self.rows[:1],
                        [*self.rows[:-1], dict(self.rows[-1], 未見=4)]):
            with self.assertRaises(ValueError):
                normalized(invalid, "0.4.1.4", "0.4.1.5", seconds=3)

    def test_version_labels(self):
        for old in ("", "0.4.1.5", "+1", "test", "1.2.3/bin"):
            with self.assertRaises(ValueError):
                normalized(self.rows, old, "0.4.1.5", seconds=3)


if __name__ == "__main__":
    unittest.main()
