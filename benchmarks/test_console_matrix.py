"""Tests for the randomized ten-system console benchmark."""

import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "vm"))

from compare_fixture import stage_compare  # noqa: E402
from console_functional import (  # noqa: E402
    check_finit_tmpfiles_output,
    parse_milestones,
    pid1_to_login_prompt_host_ms,
)
from console_matrix import (  # noqa: E402
    comparable,
    median_confidence_interval_95,
    metric_summary,
    package_manifest_metadata,
    render_summary,
)
from lab import parse_pid1_dispatch_marker  # noqa: E402


class MilestoneTests(unittest.TestCase):
    def test_finit_rejects_tmpfiles_errors_even_after_login_and_readiness(self):
        with self.assertRaisesRegex(
            RuntimeError,
            r"Finit tmpfiles setup failed: tmpfiles: Path name specifiers unsupported, skipping\.",
        ):
            check_finit_tmpfiles_output(
                "RYNIT_COMPARE_READY manager=finit entry_ns=1 ready_ns=2\n"
                "rynit-lab login: \n"
                "tmpfiles: Path name specifiers unsupported, skipping.\n"
            )

    def test_finit_accepts_boot_output_without_tmpfiles_failure(self):
        check_finit_tmpfiles_output(
            "RYNIT_FINIT_PID1_READY\nRYNIT_COMPARE_READY manager=finit\n"
        )

    def test_pid1_dispatch_marker_parser_is_strict(self):
        self.assertEqual(
            parse_pid1_dispatch_marker(
                "RYNIT_COMPARE_PID1_READY manager=dinit boottime_ns=1234567"
            ),
            {"manager": "dinit", "boottime_ns": 1234567},
        )
        self.assertIsNone(
            parse_pid1_dispatch_marker(
                "RYNIT_COMPARE_PID1_READY manager=dinit boottime_ns=0"
            )
        )
        self.assertIsNone(parse_pid1_dispatch_marker("login:"))

    def test_pid1_to_login_interval_uses_host_timestamps_and_checks_identity(self):
        report = {
            "pid1_dispatch_marker_count": 1,
            "pid1_dispatch_manager": "rynit",
            "pid1_dispatch_host_ms": 10.25,
            "console_login_ms": 50.75,
        }
        self.assertAlmostEqual(pid1_to_login_prompt_host_ms(report, "rynit"), 40.5)
        with self.assertRaisesRegex(ValueError, "duplicate"):
            pid1_to_login_prompt_host_ms({**report, "pid1_dispatch_marker_count": 2}, "rynit")
        with self.assertRaisesRegex(ValueError, "wrong manager"):
            pid1_to_login_prompt_host_ms(report, "dinit")
        with self.assertRaisesRegex(ValueError, "preceded"):
            pid1_to_login_prompt_host_ms({**report, "console_login_ms": 9.0}, "rynit")

    def test_common_manager_requires_distinct_pid1_and_service_markers(self):
        diagnostic = "\n".join(
            [
                "RYNIT_COMPARE_PID1_READY manager=rynit boottime_ns=1000000",
                "RYNIT_COMPARE_READY manager=rynit entry_ns=900000 ready_ns=5000000 "
                "pid1_rss_kib=1200 pid1_pss_kib=900 workers=20,21,22",
            ]
        )
        timings = parse_milestones(diagnostic, "rynit")
        self.assertEqual(timings["pid1_ready_guest_boottime_ms"], 1)
        self.assertEqual(timings["essential_service_ready_guest_boottime_ms"], 5)

    def test_scripted_init_requires_guest_timestamped_service_marker(self):
        diagnostic = "\n".join(
            [
                "RYNIT_COMPARE_PID1_READY manager=busybox boottime_ns=1000000",
                "RYNIT_COMPARE_SERVICE_READY manager=busybox boottime_ns=7000000",
            ]
        )
        timings = parse_milestones(diagnostic, "busybox")
        self.assertEqual(timings["pid1_ready_guest_boottime_ms"], 1)
        self.assertEqual(timings["essential_service_ready_guest_boottime_ms"], 7)

    def test_milestones_reject_duplicates_wrong_manager_and_reversed_order(self):
        base = "RYNIT_COMPARE_PID1_READY manager=rynit boottime_ns=8000000\n"
        ready = (
            "RYNIT_COMPARE_READY manager=rynit entry_ns=1000000 ready_ns=7000000 "
            "pid1_rss_kib=1200 pid1_pss_kib=900 workers=20,21,22"
        )
        with self.assertRaisesRegex(ValueError, "preceded PID 1"):
            parse_milestones(base + ready, "rynit")
        with self.assertRaisesRegex(ValueError, "wrong manager or duplicate"):
            parse_milestones(
                "RYNIT_COMPARE_PID1_READY manager=dinit boottime_ns=1000000\n" + ready,
                "rynit",
            )
        with self.assertRaisesRegex(ValueError, "duplicate milestone"):
            parse_milestones(base + base + ready.replace("ready_ns=7000000", "ready_ns=9000000"), "rynit")


class StatisticsTests(unittest.TestCase):
    def test_exact_median_interval_is_unavailable_for_small_sample(self):
        self.assertIsNone(median_confidence_interval_95([1, 2, 3, 4, 5]))

    def test_thirty_samples_include_p95_and_exact_median_interval(self):
        summary = metric_summary([float(value) for value in range(1, 31)])
        self.assertEqual(summary["n"], 30)
        self.assertEqual(summary["median"], 15.5)
        self.assertEqual(summary["p95"], 29)
        self.assertNotIn("p99", summary)
        self.assertEqual(summary["confidence_interval_95"]["lower_ms"], 10)
        self.assertEqual(summary["confidence_interval_95"]["upper_ms"], 21)

    def test_rendered_summary_includes_distribution_numbers(self):
        summary = metric_summary([float(value) for value in range(1, 31)])
        document = {
            "status": "incomplete",
            "timeout_seconds": 45,
            "boots_per_system": 30,
            "systems": {
                "rynit": {
                    "completed": 30,
                    "failed": 0,
                    "metrics": {name: summary for name in (
                        "pid1_ready_guest_boottime_ms",
                        "pid1_to_login_prompt_host_ms",
                        "essential_service_ready_guest_boottime_ms",
                        "qemu_launch_to_serial_tty_login_ms",
                    )},
                }
            },
        }
        rendered = render_summary(document)
        self.assertIn(
            "| Init | Completed / requested | Failed | Kernel → PID 1 median [95% CI] ms | "
            "PID 1 → login median [95% CI] ms | Essential services median [95% CI] ms | "
            "Boot → login median [95% CI] ms |",
            rendered,
        )
        self.assertIn("| Init | Milestone | n | Mean ms | Min ms | Max ms | Median ms | P95 ms | P99 ms | SD ms | Median 95% CI ms |", rendered)
        self.assertIn("| rynit | Kernel → PID 1 | 30 | 15.500 | 1.000 | 30.000 | 15.500 | 29.000 | unavailable |", rendered)
        self.assertIn("| rynit | PID 1 → login prompt | 30 | 15.500 |", rendered)
        summary_row = next(line for line in rendered.splitlines() if line.startswith("| rynit |"))
        self.assertEqual(len(summary_row.strip("|").split("|")), 7)
        self.assertTrue(summary_row.endswith("15.500 [10.000, 21.000] |"))

    def test_package_manifest_rejects_desktop_or_audio_packages(self):
        with TemporaryDirectory() as temporary:
            manifest = Path(temporary) / "packages.txt"
            manifest.write_text("base 3-1\nlinux 7.3-1\n")
            self.assertEqual(package_manifest_metadata(manifest)["package_count"], 2)
            manifest.write_text("base 3-1\nwireplumber 0.5-1\n")
            with self.assertRaisesRegex(ValueError, "wireplumber"):
                package_manifest_metadata(manifest)

    def test_direct_comparison_requires_equal_root_base_kernel_and_initramfs(self):
        def guest(base="a", kernel="b", initramfs="c"):
            return {
                "image": {
                    "guest_distribution": "Artix Linux",
                    "shared_base_sha256": base,
                    "common_boot_arguments": "root=LABEL=RYNIT_ARTIX rw console=ttyS0,115200n8 panic=1",
                    "kernel": {"sha256": kernel},
                    "initramfs": {"sha256": initramfs},
                },
                "guest_vcpus": 4,
                "guest_memory_mib": 4096,
                "timeout_seconds": 45,
            }

        left = guest()
        self.assertTrue(comparable(left, guest(), cpus=4, memory=4096, timeout=45))
        self.assertFalse(comparable(left, guest(kernel="different"), cpus=4, memory=4096, timeout=45))


class FixtureTests(unittest.TestCase):
    def test_first_service_marker_precedes_shared_workload(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            stage_compare(root, rival="systemd")
            marker = (root / "rynit" / "pid1-ready.service").read_text()
            mounts = (root / "rynit" / "mounts.service").read_text()
            systemd_marker = (root / "systemd" / "compare-pid1-ready.service").read_text()
            self.assertIn("ExecStart=/usr/lib/rynit/compare-boot mark pid1-ready", marker)
            self.assertIn("Requires=pid1-ready.service", mounts)
            self.assertIn("compare-boot mark pid1-ready", systemd_marker)

        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            stage_compare(root, rival="runit")
            marker_service = (root / "runit" / "services" / "pid1-ready" / "run").read_text()
            mounts_service = (root / "runit" / "services" / "mounts" / "run").read_text()
            self.assertIn("mark pid1-ready", marker_service)
            self.assertIn("compare-boot await pid1-ready", mounts_service)

    def test_scripted_init_adapters_emit_timed_pid1_and_service_markers(self):
        for rival in ("busybox", "sysvinit", "shepherd", "finit"):
            with self.subTest(rival=rival), TemporaryDirectory() as temporary:
                root = Path(temporary)
                stage_compare(root, rival=rival)
                if rival == "busybox":
                    source = root / "busybox"
                    self.assertIn("mark pid1-ready busybox", (source / "sysinit").read_text())
                    self.assertIn("mark service-ready busybox", (source / "ready").read_text())
                elif rival == "sysvinit":
                    source = root / "sysvinit"
                    self.assertIn("mark pid1-ready sysvinit", (source / "sysinit").read_text())
                    self.assertIn("mark service-ready sysvinit", (source / "ready").read_text())
                elif rival == "shepherd":
                    source = root / "shepherd" / "worker"
                    self.assertIn("mark pid1-ready shepherd", source.read_text())
                    self.assertIn("mark service-ready shepherd", source.read_text())
                else:
                    source = root / "finit" / "sysinit"
                    self.assertIn("mark pid1-ready finit", source.read_text())


if __name__ == "__main__":
    unittest.main()
