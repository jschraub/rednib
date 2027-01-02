import unittest

from inbox_budget import stats


class Distribution(unittest.TestCase):
    def test_nearest_rank_includes_tail_and_keeps_maximum_separate(self):
        self.assertEqual(stats(range(100, 0, -1)),
                         dict(n=100, median=50.5, p95=95, maximum=100))
        self.assertEqual(stats(range(1, 102))["p95"], 96)
        self.assertEqual(stats([2])["p95"], 2)
