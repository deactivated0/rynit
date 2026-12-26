import json
from pathlib import Path
import tempfile
import unittest

from concurrency import load_samples, summarize


class ConcurrencyCheckpointTests(unittest.TestCase):
    def test_recovers_completed_boot_missing_from_samples_checkpoint(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            (directory / "samples.json").write_text("[]\n")
            (directory / "004-adaptive.serial").write_text("RYNIT_READY\n")
            result = {"concurrency": "adaptive", "pressure": "idle", "error": None,
                      "target_ready_ms": 123, "minimum_jobs": 2,
                      "serial_log": "004-adaptive.serial"}
            (directory / "004-adaptive.json").write_text(json.dumps(result))
            samples = load_samples(directory)
            self.assertEqual(len(samples), 1)
            self.assertEqual(samples[0]["pair"], 4)
            self.assertEqual(samples[0]["concurrency"], "adaptive")
            self.assertEqual(samples[0]["serial_log_bytes"], 12)

    def test_completed_json_with_empty_trace_is_marked_incomplete(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            (directory / "017-static.serial").touch()
            result = {"pair": 17, "concurrency": "static", "pressure": "storage",
                      "target_ready_ms": 3307, "minimum_jobs": 4, "error": None,
                      "serial_log": "017-static.serial"}
            (directory / "017-static.json").write_text(json.dumps(result))
            samples = load_samples(directory)
            summary = summarize(samples, 83)
            self.assertEqual(summary["incomplete_logs"], 1)
            self.assertIsNone(summary["static"]["target_ready_ms"])
            self.assertIsNone(summary["paired"])

    def test_keeps_checkpoint_and_does_not_duplicate_per_boot_json(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            result = {"pair": 2, "concurrency": "static", "pressure": "idle",
                      "target_ready_ms": 100, "minimum_jobs": 4, "error": None}
            (directory / "samples.json").write_text(json.dumps([result]))
            (directory / "002-static.json").write_text(json.dumps(result))
            self.assertEqual(load_samples(directory), [result])

    def test_summary_uses_only_complete_successful_pairs(self):
        samples = [
            {"pair": 1, "concurrency": "static", "target_ready_ms": 100,
             "minimum_jobs": 4, "serial_log_bytes": 10, "error": None},
            {"pair": 1, "concurrency": "adaptive", "target_ready_ms": 120,
             "minimum_jobs": 2, "serial_log_bytes": 10, "error": None},
            {"pair": 2, "concurrency": "static", "target_ready_ms": 100,
             "minimum_jobs": 4, "serial_log_bytes": 10, "error": "boot failed"},
            {"pair": 2, "concurrency": "adaptive", "target_ready_ms": 130,
             "minimum_jobs": 1, "serial_log_bytes": 10, "error": None},
            {"pair": 3, "concurrency": "static", "target_ready_ms": 100,
             "minimum_jobs": 4, "serial_log_bytes": 0, "error": None},
            {"pair": 3, "concurrency": "adaptive", "target_ready_ms": 130,
             "minimum_jobs": 1, "serial_log_bytes": 10, "error": None},
        ]
        result = summarize(samples, 83)
        self.assertEqual(result["attempts"], 6)
        self.assertEqual(result["failures"], 1)
        self.assertEqual(result["incomplete_logs"], 1)
        self.assertEqual(result["paired"]["complete_pairs"], 1)


if __name__ == "__main__":
    unittest.main()
