"""Small deterministic tests for corpus structure, independent of Node and Bash."""

import importlib
import unittest

import campaign
import text_matrix


class CampaignTests(unittest.TestCase):
    def test_batch_boundaries_preserve_sources(self):
        for name in campaign.GENERATORS:
            with self.subTest(name=name):
                module = importlib.import_module(name)

                def generate(seed, size):
                    return [item for chunk in campaign.batches(module, seed, 64, size)
                            for item in chunk]

                batch = generate(2, 10)
                self.assertEqual(len(batch), 64)
                self.assertEqual(batch, generate(2, 64))
                self.assertNotEqual(batch, generate(3, 10))
                self.assertTrue(all(source.count("console.log(") == 1 for _, source in batch))
                if name == "equivalences":
                    for left, right in zip(batch[::2], batch[1::2]):
                        self.assertEqual(left[0][:-2], right[0][:-2])
                        self.assertNotEqual(left[1], right[1])

    def test_matrix_radices(self):
        import json
        import re

        cases = next(campaign.batches(text_matrix, 0, 140, 140))
        radices = set()
        for family, source in cases:
            data = source.split("const rows = ")[1].split(";\n")[0]
            self.assertEqual(len(json.loads(data)), text_matrix.WIDTH)
            if family == "matrix.radix":
                radices.add(int(re.search(r"parseInt\(s, (\d+)\)", source)[1]))
        self.assertEqual(radices, set(range(2, 37)))


if __name__ == "__main__":
    unittest.main()
