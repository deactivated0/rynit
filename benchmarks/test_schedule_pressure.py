import unittest
from pathlib import Path

import schedule


class SchedulerPressureTests(unittest.TestCase):
    def test_pressure_profiles_cover_memory_and_require_measurable_psi(self):
        self.assertEqual(schedule.PRESSURE, ("idle", "cpu", "memory", "storage"))
        match = schedule.MEMORY_PRESSURE.search(
            "RYNIT_MEMORY_PRESSURE some_total_delta_us=128"
        )
        self.assertIsNotNone(match)
        self.assertEqual(int(match[1]), 128)
        self.assertIsNone(schedule.MEMORY_PRESSURE.search("RYNIT_MEMORY_PRESSURE unavailable"))

    def test_image_reference_handles_external_games2_state(self):
        self.assertEqual(
            schedule.image_reference(Path("/srv/rynit/vm/state/guest.qcow2")),
            "vm/state/guest.qcow2",
        )
        self.assertEqual(schedule.image_reference(Path("/tmp/guest.qcow2")), "/tmp/guest.qcow2")


if __name__ == "__main__":
    unittest.main()
