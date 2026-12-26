"""Tests for the paired static/dynamic linkage benchmark harness."""

import unittest
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from linkage import METRICS, order_for_pair, summarize, verify_shared_inputs


def successful(variant, value):
    return {
        "variant": variant,
        "error": None,
        **{metric: value for metric in METRICS},
    }


class LinkageHarnessTests(unittest.TestCase):
    def test_order_alternates_each_pair(self):
        self.assertEqual(order_for_pair(1), ("dynamic", "static"))
        self.assertEqual(order_for_pair(2), ("static", "dynamic"))
        self.assertEqual(order_for_pair(3), ("dynamic", "static"))

    def test_summary_uses_only_complete_pairs_for_paired_difference(self):
        pairs = [
            {
                "pair": index,
                "dynamic": successful("dynamic", 100),
                "static": successful("static", 109),
            }
            for index in range(1, 31)
        ]
        pairs[4]["static"]["error"] = "failed boot"
        result = summarize(pairs)
        self.assertEqual(result["attempted_pairs"], 30)
        self.assertEqual(result["completed_pairs"], 29)
        self.assertEqual(result["failed_attempts"], {"dynamic": 0, "static": 1})
        difference = result["paired_differences"]["static_minus_dynamic"]["target_ready_ms"]
        self.assertEqual(difference["median"], 9)
        self.assertEqual(difference["median_rank_interval_95"], [9, 9])

    def test_shared_input_validation_requires_same_kernel_and_exact_backing_chain(self):
        dynamic = [{"sha256": "dynamic"}, {"sha256": "base"}]
        static = [{"sha256": "static"}, {"sha256": "dynamic"}, {"sha256": "base"}]
        verify_shared_inputs(
            {"dynamic": dynamic, "static": static},
            {"dynamic": ("kernel", "initramfs"), "static": ("kernel", "initramfs")},
        )
        with self.assertRaisesRegex(ValueError, "kernel and initramfs"):
            verify_shared_inputs(
                {"dynamic": dynamic, "static": static},
                {"dynamic": ("kernel", "initramfs"), "static": ("other", "initramfs")},
            )
        with self.assertRaisesRegex(ValueError, "linked overlay"):
            verify_shared_inputs(
                {"dynamic": dynamic, "static": [{"sha256": "static"}, {"sha256": "different"}]},
                {"dynamic": ("kernel", "initramfs"), "static": ("kernel", "initramfs")},
            )


if __name__ == "__main__":
    unittest.main()
