"""Local gate for the differential harness."""

import subprocess
import unittest

import run


class RunnerTests(unittest.TestCase):
    def test_seed_and_count(self):
        for paired, size in [(False, 256), (True, 64)]:
            first = list(run.corpus(42, 64, paired))
            self.assertEqual(len(first), size)
            self.assertEqual(first, list(run.corpus(42, 64, paired)))
            self.assertNotEqual(first, list(run.corpus(43, 64, paired)))
            if paired:
                for a, b in zip(first[::2], first[1::2]):
                    self.assertEqual(a[0][:-2], b[0][:-2])
                    self.assertNotEqual(a[1], b[1])

    def test_classification(self):
        for code, out, err, expected in [
            (0, b"1\n", b"", "match"),
            (0, b"1", b"", "wrong"),
            (0, b"1\n", b"error", "diagnostic"),
            (1, b"1\n", b"error", "runtime"),
            (-9, b"", b"", "runtime"),
        ]:
            with self.subTest(expected=expected):
                result = subprocess.CompletedProcess([], code, out, err)
                self.assertEqual(run.classify(result, b"1\n"), expected)


if __name__ == "__main__":
    unittest.main()
