import tempfile
import unittest
from pathlib import Path

from PIL import Image

from temporal_pairs import build_pairs, score_signal


class SignalPairs(unittest.TestCase):
    def test_error_accounting(self):
        click, hold = "«click!800,300»", "«noop!»"
        for pred, gold, outcome in [
            (click, hold, "false_release"), (hold, click, "missed"),
            ("«click!805,299»", click, "hit"), ("«click!800,600»", click, "wrong_target"),
            (hold, hold, "correct_hold"), ("bad", hold, "invalid"), ("«click!e5»", click, "invalid"),
            ("«noop!>click!800,300»", hold, "invalid"),
        ]:
            self.assertEqual(score_signal(pred, gold)[outcome], 1)

    def test_direction_and_split(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            paths = set()
            for held_out in (False, True):
                rows = list(build_pairs(root, 20, 42, held_out))
                self.assertEqual(len(rows), 120)
                split = {path for row in rows for path in row["images"]}
                self.assertTrue(paths.isdisjoint(split))
                paths.update(split)
                for path in split:
                    with Image.open(root / path) as image:
                        self.assertEqual(image.size, (512, 288))
                for start in range(0, len(rows), 6):
                    rise, steady, other, fall, both, swap = rows[start:start+6]
                    self.assertEqual(rise["images"][1], steady["images"][1])
                    self.assertNotEqual(rise["images"][0], steady["images"][0])
                    self.assertEqual(rise["user"], steady["user"])
                    self.assertEqual(len(rise["user"].splitlines()), 3)
                    for row in (steady, other, fall):
                        self.assertEqual(row["target"], "«noop!»")
                    for row in (rise, both, swap):
                        self.assertEqual(row["target"], rise["target"])
                        x, y = map(int, row["target"].removeprefix("«click!").removesuffix("»").split(","))
                        self.assertEqual(x < 500, held_out)
                        mask = int(Path(rise["images"][1]).stem.split("_")[-1])
                        self.assertEqual(y < 500, mask == 1)


if __name__ == "__main__":
    unittest.main()
