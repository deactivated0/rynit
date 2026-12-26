import unittest
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from desktop_schedule import paired_delta, readiness_outcome


class PairedDeltaTests(unittest.TestCase):
    def test_reports_median_and_pair_direction(self):
        result = paired_delta([
            {"static": {"authenticated_to_desktop_ready_ms": 100},
             "adaptive": {"authenticated_to_desktop_ready_ms": 80}},
            {"static": {"authenticated_to_desktop_ready_ms": 120},
             "adaptive": {"authenticated_to_desktop_ready_ms": 130}},
            {"static": {"authenticated_to_desktop_ready_ms": 200},
             "adaptive": {"authenticated_to_desktop_ready_ms": 200}},
        ], seed=7)

        self.assertEqual(result["complete_pairs"], 3)
        self.assertEqual(result["median_difference_ms"], 0)
        self.assertEqual(result["adaptive_faster_pairs"], 1)
        self.assertEqual(result["same_ms_pairs"], 1)
        lower, upper = result["bootstrap_median_interval_95_ms"]
        self.assertLessEqual(lower, upper)

    def test_empty_pairs_have_no_estimate(self):
        self.assertIsNone(paired_delta([], seed=7))

    def test_readiness_outcome_keeps_crossing_interval_inconclusive(self):
        self.assertIn("does not establish", readiness_outcome({
            "bootstrap_median_interval_95_ms": [-2, 3],
        }))

    def test_readiness_outcome_respects_adaptive_minus_static_sign(self):
        self.assertIn("Static scheduling", readiness_outcome({
            "bootstrap_median_interval_95_ms": [1, 3],
        }))
        self.assertIn("Adaptive scheduling", readiness_outcome({
            "bootstrap_median_interval_95_ms": [-3, -1],
        }))


if __name__ == "__main__":
    unittest.main()
