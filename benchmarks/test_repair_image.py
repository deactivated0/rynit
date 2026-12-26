import unittest

from repair_image import e2fsck_exit_code


class E2fsckExitCodeTests(unittest.TestCase):
    def test_accepts_clean_filesystem(self):
        self.assertEqual(e2fsck_exit_code(b"RYNIT_E2FSCK_EXIT=0\n"), 0)

    def test_accepts_successful_repair(self):
        self.assertEqual(e2fsck_exit_code(b"RYNIT_E2FSCK_EXIT=1\n"), 1)

    def test_accepts_terminal_crlf(self):
        self.assertEqual(e2fsck_exit_code(b"RYNIT_E2FSCK_EXIT=0\r\n"), 0)

    def test_rejects_failure_status(self):
        with self.assertRaisesRegex(ValueError, "failure status 4"):
            e2fsck_exit_code(b"RYNIT_E2FSCK_EXIT=4\n")

    def test_rejects_missing_or_ambiguous_markers(self):
        for serial in (b"", b"RYNIT_E2FSCK_EXIT=0\nRYNIT_E2FSCK_EXIT=1\n"):
            with self.subTest(serial=serial), self.assertRaisesRegex(ValueError, "exactly one"):
                e2fsck_exit_code(serial)


if __name__ == "__main__":
    unittest.main()
