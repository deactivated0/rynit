import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from topology_schedule import checkpoint, resume_pairs


class TopologyResumeTests(unittest.TestCase):
    def test_keeps_committed_pairs_and_archives_uncommitted_output(self):
        with TemporaryDirectory() as temporary:
            store = Path(temporary)
            pair = {
                "pair": 1,
                "order": ["logical", "cores"],
                "logical": {"error": None},
                "cores": {"error": None},
            }
            checkpoint(store / "samples.json", [pair])
            (store / "001-logical.serial").write_text("complete boot")
            (store / "002-cores.serial").write_text("interrupted boot")

            self.assertEqual(resume_pairs(store, 2), [pair])
            self.assertEqual(json.loads((store / "samples.json").read_text()), [pair])
            self.assertTrue((store / "001-logical.serial").is_file())
            self.assertFalse((store / "002-cores.serial").exists())
            archived, = (store / "interrupted").glob("*/002-cores.serial")
            self.assertEqual(archived.read_text(), "interrupted boot")

    def test_rejects_an_out_of_order_checkpoint(self):
        with TemporaryDirectory() as temporary:
            store = Path(temporary)
            checkpoint(store / "samples.json", [{"pair": 2}])
            with self.assertRaisesRegex(ValueError, "invalid saved pair sequence"):
                resume_pairs(store, 2)


if __name__ == "__main__":
    unittest.main()
