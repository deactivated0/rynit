import hashlib
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import boot
from hash_cache import Sha256Cache


class ImageChainTests(unittest.TestCase):
    def test_default_hash_cache_stays_under_games2_vm_state(self):
        path = Sha256Cache.default_path()
        root = Path(__file__).resolve().parents[1]
        state = (root / "vm" / "state").resolve()
        self.assertTrue(path.resolve().parent.is_relative_to(state))
        self.assertEqual(state.stat().st_dev, root.stat().st_dev)

    def test_hash_cache_override_cannot_move_cache_off_games2(self):
        root = Path(__file__).resolve().parents[1]
        outside = Path.home()
        if outside.stat().st_dev == root.stat().st_dev:
            outside = Path("/tmp")
        if outside.stat().st_dev == root.stat().st_dev:
            self.skipTest("no existing filesystem outside Games2")
        override = outside / "rynit-hash-cache-must-not-be-created.json"
        with patch.dict(os.environ, {"RYNIT_BENCH_HASH_CACHE": str(override)}):
            with self.assertRaisesRegex(ValueError, "under vm/state on Games2"):
                Sha256Cache.default_path()

    def test_benchmark_output_root_rejects_ssd_override_before_creating_it(self):
        import sys
        sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "vm"))
        import lab

        outside = Path.home()
        if outside.stat().st_dev == lab.SOURCE_STATE.resolve().stat().st_dev:
            outside = Path("/tmp")
        if outside.stat().st_dev == lab.SOURCE_STATE.resolve().stat().st_dev:
            self.skipTest("no existing filesystem outside Games2")
        requested = outside / "rynit-benchmark-output-must-not-exist"
        with patch.dict(os.environ, {"RYNIT_BENCHMARK_RUNS": str(requested)}):
            with self.assertRaisesRegex(RuntimeError, "must stay on Games2"):
                lab.benchmark_runs_root()
        self.assertFalse(requested.exists())

    def test_image_chain_hashes_each_layer_in_order(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            top = root / "top.qcow2"
            base = root / "base.qcow2"
            top.write_bytes(b"top-layer")
            base.write_bytes(b"base-layer")
            rows = [
                {
                    "filename": str(top),
                    "virtual-size": 12288,
                    "actual-size": 100,
                    "backing-filename": str(base),
                },
                {
                    "filename": str(base),
                    "virtual-size": 12288,
                    "actual-size": 90,
                },
            ]
            with patch.object(
                boot.subprocess,
                "check_output",
                return_value=json.dumps(rows),
            ) as check_output:
                manifest = boot.image_chain(top)

            check_output.assert_called_once()
            self.assertEqual([row["name"] for row in manifest], ["top.qcow2", "base.qcow2"])
            self.assertEqual(
                [row["sha256"] for row in manifest],
                [
                    hashlib.sha256(b"top-layer").hexdigest(),
                    hashlib.sha256(b"base-layer").hexdigest(),
                ],
            )
            self.assertEqual(manifest[0]["backing_file"], "base.qcow2")
            self.assertIsNone(manifest[1]["backing_file"])
            self.assertEqual(
                manifest[0]["path"],
                str(top.resolve().relative_to(boot.lab.ROOT))
                if top.resolve().is_relative_to(boot.lab.ROOT)
                else str(top.resolve()),
            )

    def test_image_chain_hashes_are_reused_and_reported(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            image = root / "image.qcow2"
            image.write_bytes(b"unchanged image")
            rows = [{"filename": str(image), "virtual-size": 4096, "actual-size": image.stat().st_size}]
            cache_path = root / "private-cache" / "sha256.json"
            with patch.object(Sha256Cache, "default_path", return_value=cache_path):
                with patch.object(boot, "_HASH_CACHE", None):
                    with patch.object(boot.subprocess, "check_output", return_value=json.dumps(rows)):
                        first = boot.image_chain(image)
                        second = boot.image_chain(image)
                    self.assertEqual(first, second)
                    self.assertEqual(boot.hash_cache_report(), {
                        "mode": "metadata-validated SHA-256 cache",
                        "path": str(cache_path),
                        "hits": 1,
                        "misses": 1,
                    })
            self.assertEqual(json.loads(cache_path.read_text())["version"], 1)

    def test_image_chain_rejects_empty_result(self):
        with patch.object(boot.subprocess, "check_output", return_value="[]"):
            with self.assertRaisesRegex(ValueError, "empty or invalid"):
                boot.image_chain(Path("/unused.qcow2"))


if __name__ == "__main__":
    unittest.main()
