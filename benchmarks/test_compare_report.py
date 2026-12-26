import hashlib
import tempfile
import unittest
from pathlib import Path

from compare import summarize
from report_compare import format_stat, render_report, verify_shutdown, write_manifest


def sample_pair(index):
    def result(manager):
        ready = 100 + index if manager == "rynit" else 110 + index
        poweroff = 10 if manager == "rynit" else 14
        pss = 900 if manager == "rynit" else 500
        supervisor_pss = 900 if manager == "rynit" else 1_200
        return {
            "error": "",
            "manager_to_ready_ms": ready,
            "login_ready_ms": 1_000 + index,
            "pid1_rss_kib": pss + 100,
            "pid1_pss_kib": pss,
            "supervisor_rss_kib": supervisor_pss + 100,
            "supervisor_pss_kib": supervisor_pss,
            "supervisor_count": 1 if manager == "rynit" else 4,
            "poweroff_ms": poweroff,
        }

    return {"pair": index + 1, "order": ["rynit", "runit"], "rynit": result("rynit"), "runit": result("runit")}


class CompareReportTests(unittest.TestCase):
    def test_report_uses_paired_direction_and_omits_small_sample_p99(self):
        pairs = [sample_pair(index) for index in range(30)]
        config = {
            "guests": ["rynit", "runit"],
            "pairs": 30,
            "native_shutdown": True,
            "guest_distribution": "Artix Linux",
            "guest_vcpus": 4,
            "guest_memory_mib": 4096,
            "qemu": "QEMU test",
            "host_processor": "test CPU",
            "host_kernel": "test kernel",
            "qemu_disk_cache": "none",
        }
        summary = summarize(pairs, shutdown=True, managers=("rynit", "runit"))
        report = render_report(config, summary, "0.1.0-test")

        self.assertIn("Workload readiness: Rynit faster in 30/30 pairs", report)
        self.assertIn("Login readiness: no established winner", report)
        self.assertIn("Poweroff: Rynit faster in 30/30 pairs", report)
        self.assertIn("Rynit `0.1.0-test`", report)
        self.assertNotIn("P99 ", format_stat(summary["rynit"]["manager_to_ready_ms"]))

    def test_report_supports_target_cpu_build_comparisons(self):
        pairs = []
        for index in range(30):
            candidate = sample_pair(index)["rynit"]
            reference = sample_pair(index)["runit"]
            candidate["manager_to_ready_ms"] = 600 + index
            reference["manager_to_ready_ms"] = 650 + index
            candidate["login_ready_ms"] = 7_000 + index
            reference["login_ready_ms"] = 7_020 + index
            candidate["poweroff_ms"] = 80
            reference["poweroff_ms"] = 82
            pairs.append({
                "pair": index + 1,
                "order": ["candidate", "reference"],
                "candidate": candidate,
                "reference": reference,
            })
        config = {
            "guests": ["candidate", "reference"],
            "pairs": 30,
            "native_shutdown": True,
            "guest_distribution": "Artix Linux",
            "guest_vcpus": 4,
            "guest_memory_mib": 4096,
            "qemu": "QEMU test",
            "host_processor": "AMD Ryzen 5 3600",
            "host_kernel": "test kernel",
            "qemu_disk_cache": "none",
            "build_comparison": {
                "reference": "portable x86_64 Artix package",
                "candidate_target_cpu": "znver2",
                "candidate_build": "same source and Artix toolchain, built inside guest",
            },
        }
        summary = summarize(pairs, shutdown=True, managers=("candidate", "reference"))
        report = render_report(config, summary, "0.1.0-test")
        self.assertIn("Rynit `0.1.0-test` build comparison", report)
        self.assertIn("Zen 2 candidate (`znver2`)", report)
        self.assertIn("Portable x86_64 reference", report)
        self.assertIn("Workload readiness: Zen 2 candidate faster in 30/30 pairs", report)
        self.assertIn("candidate was compiled inside the Artix guest", report)

    def test_report_supports_secure_mimalloc_build_comparisons(self):
        pairs = []
        for index in range(30):
            candidate = sample_pair(index)["rynit"]
            reference = sample_pair(index)["runit"]
            candidate["manager_to_ready_ms"] = 600 + index
            reference["manager_to_ready_ms"] = 650 + index
            candidate["login_ready_ms"] = 7_000 + index
            reference["login_ready_ms"] = 7_020 + index
            candidate["poweroff_ms"] = 80
            reference["poweroff_ms"] = 82
            pairs.append({
                "pair": index + 1,
                "order": ["candidate", "reference"],
                "candidate": candidate,
                "reference": reference,
            })
        config = {
            "guests": ["candidate", "reference"],
            "pairs": 30,
            "native_shutdown": True,
            "guest_distribution": "Artix Linux",
            "guest_vcpus": 4,
            "guest_memory_mib": 4096,
            "qemu": "QEMU test",
            "host_processor": "AMD Ryzen 5 3600",
            "host_kernel": "test kernel",
            "qemu_disk_cache": "none",
            "build_comparison": {
                "reference": "portable x86_64 Artix package using Rust System allocator",
                "candidate_allocator": "mimalloc-secure",
                "candidate_build": "same source and Artix toolchain, allocator candidate built inside guest",
                "rustc_version": "rustc 1.100.1 (test)",
                "c_compiler_version": "16.2.1",
                "default_sha256": "a" * 64,
                "candidate_sha256": "b" * 64,
            },
        }
        summary = summarize(pairs, shutdown=True, managers=("candidate", "reference"))
        report = render_report(config, summary, "0.1.0-test")
        self.assertIn("MiMalloc secure allocator", report)
        self.assertIn("Rust System allocator", report)
        self.assertIn("Workload readiness: MiMalloc secure candidate faster in 30/30 pairs", report)
        self.assertIn("C compiler: `16.2.1`", report)
        self.assertIn("C libraries in the process continue to use their own allocator interfaces", report)

    def test_build_comparison_shutdown_checks_both_rynit_binaries(self):
        config = {"guests": ["candidate", "reference"], "native_shutdown": True}
        pair = {
            "pair": 1,
            "candidate": {"error": None, "shutdown_forced": False, "shutdown_root_read_only": True},
            "reference": {"error": None, "shutdown_forced": False, "shutdown_root_read_only": True},
        }
        verify_shutdown(config, Path("."), [pair])
        pair["reference"]["shutdown_root_read_only"] = False
        with self.assertRaisesRegex(ValueError, "reference shutdown"):
            verify_shutdown(config, Path("."), [pair])

    def test_report_includes_p99_for_one_hundred_samples(self):
        pairs = [sample_pair(index) for index in range(100)]
        summary = summarize(pairs, shutdown=True, managers=("rynit", "runit"))
        self.assertIn("p99", summary["rynit"]["manager_to_ready_ms"])
        self.assertIn("P99", format_stat(summary["rynit"]["manager_to_ready_ms"]))

    def test_instrumented_report_separates_pmu_counters_from_timing(self):
        pairs = [sample_pair(index) for index in range(30)]
        for pair in pairs:
            pair["rynit"]["perf_counters"] = {
                "cycles": 1000 + pair["pair"], "instructions": 800,
                "cache-misses": 50, "context-switches": 4, "page-faults": 7,
            }
            pair["runit"]["perf_counters"] = {
                "cycles": 1200 + pair["pair"], "instructions": 900,
                "cache-misses": 60, "context-switches": 5, "page-faults": 8,
            }
        config = {
            "guests": ["rynit", "runit"], "pairs": 30, "native_shutdown": False,
            "guest_distribution": "Artix Linux", "guest_vcpus": 4, "guest_memory_mib": 4096,
            "qemu": "QEMU test", "host_processor": "test CPU", "host_kernel": "test kernel",
            "qemu_disk_cache": "none", "hardware_counters": {
                "events": ["cycles", "instructions", "cache-misses", "context-switches", "page-faults"],
                "overhead": "perf runs inside the guest",
            },
        }
        summary = summarize(pairs, managers=("rynit", "runit"))
        report = render_report(config, summary, "0.1.0-test")
        self.assertIn("Guest-wide PMU counters through workload readiness", report)
        self.assertIn("must not be compared with uninstrumented runs", report)
        self.assertIn("| cycles |", report)

    def test_manifest_covers_files_but_not_itself(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "README.md").write_text("report")
            (root / "summary.json").write_text("{}\n")
            count = write_manifest(root)
            self.assertEqual(count, 2)
            entries = (root / "checksums.sha256").read_text().splitlines()
            self.assertEqual(len(entries), 2)
            for entry in entries:
                digest, name = entry.split("  ", 1)
                self.assertEqual(hashlib.sha256((root / name).read_bytes()).hexdigest(), digest)


if __name__ == "__main__":
    unittest.main()
