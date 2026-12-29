"""Regression tests for the size-framed syscall trace transport."""

import gzip
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from compare import extract_syscall_trace  # noqa: E402


class ExtractSyscallTraceTests(unittest.TestCase):
    def frame(self, trace: bytes, serial: bytes = b"ready\n") -> bytes:
        compressed = gzip.compress(trace)
        return (
            b"RYNIT_TRACE_LOSS=0\n"
            + f"RYNIT_TRACE_GZIP_BYTES={len(compressed)}\n".encode()
            + compressed
            + b"\nRYNIT_TRACE_GZIP_COMPLETE\n"
            + serial
        )

    def test_extracts_binary_framed_trace_and_preserves_following_serial(self):
        trace = b"trace\nwith\x00bytes\n"
        serial = b"RYNIT_COMPARE_READY manager=rynit\n"
        self.assertEqual(extract_syscall_trace(self.frame(trace, serial)), (trace, serial))

    def test_rejects_truncated_compressed_payload(self):
        framed = self.frame(b"some trace")
        size_marker = b"RYNIT_TRACE_GZIP_BYTES="
        size_start = framed.index(size_marker) + len(size_marker)
        payload_start = framed.index(b"\n", size_start) + 1
        payload_end = payload_start + int(framed[size_start:payload_start - 1])
        framed = framed[:payload_end - 1] + framed[payload_end:]
        with self.assertRaisesRegex(ValueError, "truncated or incomplete"):
            extract_syscall_trace(framed)

    def test_rejects_duplicate_loss_marker(self):
        with self.assertRaisesRegex(ValueError, "missing or duplicate loss-checked"):
            extract_syscall_trace(self.frame(b"trace") + b"RYNIT_TRACE_LOSS=0\n")

    def test_rejects_invalid_compressed_payload(self):
        payload = b"not gzip data"
        framed = (
            b"RYNIT_TRACE_LOSS=0\n"
            + f"RYNIT_TRACE_GZIP_BYTES={len(payload)}\n".encode()
            + payload
            + b"\nRYNIT_TRACE_GZIP_COMPLETE\n"
        )
        with self.assertRaisesRegex(ValueError, "could not decompress"):
            extract_syscall_trace(framed)


if __name__ == "__main__":
    unittest.main()
