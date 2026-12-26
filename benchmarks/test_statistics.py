"""Regression tests for sample-size-aware benchmark summaries."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from boot import describe  # noqa: E402
from compare import describe_paired  # noqa: E402


class DescribeTests(unittest.TestCase):
    def test_empty_samples_have_no_summary(self):
        self.assertIsNone(describe([]))

    def test_thirty_samples_report_p95_but_not_uninformative_p99(self):
        summary = describe(list(range(1, 31)))
        self.assertEqual(summary["p95"], 29)
        self.assertNotIn("p99", summary)

    def test_p99_is_omitted_below_one_hundred_samples(self):
        summary = describe(list(range(1, 100)))
        self.assertEqual(summary["p95"], 95)
        self.assertNotIn("p99", summary)

    def test_one_hundred_samples_report_nearest_rank_p99(self):
        summary = describe(list(range(1, 101)))
        self.assertEqual(summary["p95"], 95)
        self.assertEqual(summary["p99"], 99)

    def test_paired_summary_keeps_direction_and_tail_statistics(self):
        values = list(range(-60, 60))
        summary = describe_paired(values)
        self.assertEqual(summary["p99"], 58)
        self.assertEqual(summary["first_lower"], 60)
        self.assertEqual(summary["equal"], 1)
        self.assertEqual(summary["first_higher"], 59)
        self.assertEqual(sum((summary["first_lower"], summary["equal"], summary["first_higher"])), 120)


if __name__ == "__main__":
    unittest.main()
