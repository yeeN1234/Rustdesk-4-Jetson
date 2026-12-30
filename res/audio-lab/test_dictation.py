"""Fixed scoring fixtures, no recognition service or sound devices."""
from pathlib import Path
from unittest.mock import patch
import unittest

import numpy as np
import dictation as d
import dictation_short as short


class Dictation(unittest.TestCase):
    def test_normalization_and_language_units(self):
        self.assertEqual(d.tokens(" 九、二，4！八 三一　", "zh-TW"), list("924831"))
        self.assertEqual(d.tokens("Nine, two FOUR eight 3１!", "en-US"),
                         d.tokens("924831", "en-US"))
        self.assertEqual(d.tokens("麥克風 音量。", "zh-TW"), list("麥克風音量"))
        self.assertEqual(d.tokens("This is a test.", "en-US"), ["this", "is", "a", "test"])
        with self.assertRaises(ValueError):
            d.tokens("word", "unknown")

    def test_edits_include_insertions_and_deletions(self):
        for target, seen, error in [("ABC", "ABC", 0), ("", "extra", 5), ("ABC", "", 3),
                                    ("ABC", "AC", 1), ("ABC", "ADC", 1), ("AB", "BA", 2),
                                    ("XYZ", "VWXYZW", 3)]:
            self.assertEqual(d.edits(target, seen), error)
        self.assertEqual(d.edits(["a", "long", "word"], ["a", "w"]), 2)

    def test_empty_recognition_counts_as_deletions(self):
        signal = np.zeros(480)
        sources = [("zh-TW", 0, -6, signal)] * 12
        with patch.object(d, "synthetic_signals", return_value=sources), \
                patch.object(d, "recognize", return_value=[]), \
                patch.object(d, "encode", return_value=(signal[:-120], signal[:-120])), \
                patch("builtins.print"):
            results = d.run(Path("."), None)
        self.assertEqual(len(results), 120)
        for row in results:
            item = dict(zip(d.COLUMNS, row))
            self.assertEqual(item["edits"], item["reference_units"])
            self.assertEqual(item["recognized_units"], 0)
            self.assertEqual(item["error_rate_pct"], 100)

    def test_sentence_boundaries_and_original_units(self):
        self.assertEqual(short.score(list("時間"), [], []), (2, 0, 2, 0, 0, 0))
        self.assertEqual(short.score(list("時間"), list("時"), list("時間")), (2, 1, 1, 1, 1, 0))
        self.assertEqual(short.score(list("時間"), list("石間"), list("石間")), (2, 2, 1, 0, 0, 1))
        self.assertEqual(len(set(short.TEXT)), 12)
        self.assertEqual(len(set(short.CASES)), 7)
        self.assertTrue(set(short.CASES) <= set(d.MODES))

    def test_match_level_only_scales_calibrated_synthetic_signals(self):
        for dbfs in (-6, -24, -42):
            samples = np.array([-1., 0., 1.]) * 10 ** (dbfs / 20.)
            self.assertTrue(np.allclose(d.match_level(samples, dbfs),
                                        np.array([-1., 0., 1.]) * 10 ** (-6 / 20.), atol=.001))
        for original in (-12, -36):
            signal = np.array([1., 0., -1.]) * 10 ** (original / 20.)
            restored = d.match_level(signal, original, -12)
            self.assertTrue(np.allclose(restored, np.array([1., 0., -1.]) * 10 ** (-12/20.), atol=.001))
        with self.assertRaises(ValueError):
            d.match_level(np.ones(3), -24)
        with self.assertRaises(ValueError):
            d.match_level(np.ones(3), -72)

    def test_paired_scoring_does_not_replace_original(self):
        samples = np.full(480, .01)
        with patch.object(short, "TEXT", ("測試",)), patch.object(short, "CASES", ((0, 0, "pcm"),)), \
                patch.object(short, "synthesize", return_value=samples), \
                patch.object(short, "recognize", side_effect=[[], list("測試")] * 4), \
                patch("builtins.print"):
            original, matched = short.trial(Path("."), None, True)
        self.assertEqual(len(matched), 4)
        for a, b in zip(original, matched):
            self.assertEqual(a[:6], b[:6])
            self.assertEqual((a[8], b[8]), (2, 0))

    def test_reference_units_remain_in_sync(self):
        for lang in ("zh-TW", "en-US"):
            phrase = Path(__file__).with_name(f"phrase.{lang}.txt").read_text("utf-8-sig")
            self.assertGreater(len(d.tokens(phrase, lang)), 30)
        self.assertEqual(len(set(d.MODES)), 10)
        self.assertEqual((d.MODES[0][2], d.MODES[-1][2]), ("pcm", "repeat"))


if __name__ == "__main__":
    unittest.main()
