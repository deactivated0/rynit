import os
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from compare import (ARCH_MANAGERS, COMPARISON_MANAGERS, METRICS, Sha256Cache,
                    build_comparison_metadata, check_native_startup, comparison_distribution, comparison_execution_metadata,
                    comparison_root_label, describe_paired,
                    parse_candidate_allocator_build_record, parse_candidate_build_record,
                    qemu_disk_cache_mode, read_perf_counters, read_ready, require_read_only_shutdown,
                    read_unit_timings, summarize)
from compare_fixture import stage_compare


class Sha256CacheTests(unittest.TestCase):
    def test_reuses_hash_for_unchanged_file(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            image = root / "image.qcow2"
            image.write_bytes(b"original image content")
            cache_path = root / "cache" / "sha256.json"

            first = Sha256Cache(cache_path)
            expected = first.sha256(image)
            self.assertEqual(first.report(), {
                "mode": "metadata-validated SHA-256 cache", "path": str(cache_path.resolve()),
                "hits": 0, "misses": 1,
            })
            first.save()

            second = Sha256Cache(cache_path)
            self.assertEqual(second.sha256(image), expected)
            self.assertEqual(second.report(), {
                "mode": "metadata-validated SHA-256 cache", "path": str(cache_path.resolve()),
                "hits": 1, "misses": 0,
            })

    def test_rehashes_file_after_content_or_identity_changes(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            image = root / "image.qcow2"
            image.write_bytes(b"first image")
            cache_path = root / "cache" / "sha256.json"
            first = Sha256Cache(cache_path)
            old_digest = first.sha256(image)
            first.save()

            image.write_bytes(b"replacement image with a different size")
            second = Sha256Cache(cache_path)
            new_digest = second.sha256(image)
            self.assertNotEqual(old_digest, new_digest)
            self.assertEqual(second.report()["misses"], 1)

    def test_rehashes_same_size_content_with_restored_mtime(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            image = root / "image.qcow2"
            image.write_bytes(b"first image")
            original = image.stat()
            cache_path = root / "cache" / "sha256.json"
            first = Sha256Cache(cache_path)
            old_digest = first.sha256(image)
            first.save()

            image.write_bytes(b"other image")
            os.utime(image, ns=(original.st_atime_ns, original.st_mtime_ns))
            second = Sha256Cache(cache_path)
            new_digest = second.sha256(image)
            self.assertEqual(image.stat().st_size, original.st_size)
            self.assertEqual(image.stat().st_mtime_ns, original.st_mtime_ns)
            self.assertNotEqual(old_digest, new_digest)
            self.assertEqual(second.report()["misses"], 1)

    def test_corrupt_cache_falls_back_to_fresh_hash(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            image = root / "image.qcow2"
            image.write_bytes(b"image")
            cache_path = root / "cache" / "sha256.json"
            cache_path.parent.mkdir(mode=0o700)
            cache_path.write_text("not valid JSON")

            cache = Sha256Cache(cache_path)
            self.assertEqual(cache.sha256(image), Sha256Cache(cache_path).sha256(image))
            self.assertEqual(cache.report()["misses"], 1)

    def test_rejects_cache_directory_with_unsafe_permissions(self):
        with TemporaryDirectory() as temporary:
            directory = Path(temporary) / "public-cache"
            directory.mkdir(mode=0o755)
            directory.chmod(0o755)
            with self.assertRaisesRegex(PermissionError, "must be private"):
                Sha256Cache(directory / "sha256.json")


class BenchmarkMetadataTests(unittest.TestCase):
    def test_finit_tmpfiles_failure_is_not_counted_as_a_successful_boot(self):
        for directive in (b"Q", b"h"):
            with self.subTest(directive=directive), self.assertRaisesRegex(ValueError, "tmpfiles"):
                check_native_startup("finit", b"tmpfiles: Unsupported tmpfiles command '" + directive + b"'\nready")
        with self.assertRaisesRegex(ValueError, "tmpfiles reported a startup error"):
            check_native_startup("finit", b"tmpfiles: unable to apply configuration\nready")
        check_native_startup("finit", b"ready\n")

    def test_shutdown_requires_a_complete_read_only_marker(self):
        for manager in ("sysvinit", "shepherd", "busybox", "finit"):
            marker = f"RYNIT_COMPARE_{manager.upper()}_ROOT_READ_ONLY".encode()
            require_read_only_shutdown(manager, b"boot\r\n" + marker + b"\r\npoweroff")
            for console in (b"poweroff", marker + b"_extra"):
                with self.subTest(manager=manager, console=console), self.assertRaisesRegex(ValueError, "read-only root"):
                    require_read_only_shutdown(manager, console)

    def test_comparison_modes_select_their_matching_distribution_and_root(self):
        self.assertEqual(COMPARISON_MANAGERS,
                         ("dinit", "s6", "openrc", "runit", "systemd", "busybox", "sysvinit", "shepherd", "finit"))
        for manager in ARCH_MANAGERS:
            self.assertEqual(comparison_distribution(manager), "Arch Linux")
            self.assertEqual(comparison_root_label(manager), "RYNIT_ARCH")
        for manager in ("dinit", "s6", "openrc", "runit"):
            self.assertEqual(comparison_distribution(manager), "Artix Linux")
            self.assertEqual(comparison_root_label(manager), "RYNIT_ARTIX")

    def test_tcg_comparisons_are_marked_as_functional_not_competitive_timing(self):
        with patch.dict(os.environ, {"RYNIT_LAB_ACCEL": "tcg"}):
            self.assertEqual(comparison_execution_metadata(), {
                "qemu_accelerator": "tcg",
                "competitive_timing_valid": False,
            })
        with patch.dict(os.environ, {}, clear=True):
            self.assertEqual(comparison_execution_metadata(), {
                "qemu_accelerator": "kvm",
                "competitive_timing_valid": True,
            })

    def test_shared_guest_bootstrap_accepts_every_paired_comparison_manager(self):
        bootstrap = (Path(__file__).resolve().parent.parent / "vm" / "guest-compare-init.sh").read_text()
        for manager in ("rynit", *COMPARISON_MANAGERS):
            self.assertIn(f"rynit.compare={manager}", bootstrap)

    def test_records_qemu_disk_cache_mode_and_default(self):
        with patch.dict(os.environ, {"RYNIT_LAB_DISK_CACHE": "writeback"}):
            self.assertEqual(qemu_disk_cache_mode(), "writeback")
        with patch.dict(os.environ, {}, clear=True):
            self.assertEqual(qemu_disk_cache_mode(), "none")

    def test_zen2_build_comparison_is_identified_and_portable_default_is_unlabeled(self):
        self.assertIsNone(build_comparison_metadata(None))
        self.assertEqual(build_comparison_metadata("znver2"), {
            "reference": "portable x86_64 Artix package",
            "candidate_target_cpu": "znver2",
            "candidate_build": "same source and Artix toolchain, built inside guest",
        })
        self.assertEqual(build_comparison_metadata(None, "mimalloc-secure"), {
            "reference": "portable x86_64 Artix package using Rust System allocator",
            "candidate_allocator": "mimalloc-secure",
            "candidate_build": "same source and Artix toolchain, allocator candidate built inside guest",
        })

    def test_candidate_build_record_binds_cpu_compiler_and_distinct_hashes(self):
        portable_hash = "a" * 64
        candidate_hash = "b" * 64
        line = (
            "RYNIT_COMPARE_CANDIDATE_READY target_cpu=znver2 "
            "rustc=rustc_1.100.1_(test) portable_sha256=" + portable_hash +
            " candidate_sha256=" + candidate_hash
        )
        record = parse_candidate_build_record(("\x1b[32m" + line + "\x1b[0m\n").encode(), "znver2")
        self.assertEqual(record["candidate_target_cpu"], "znver2")
        self.assertEqual(record["portable_sha256"], portable_hash)
        self.assertEqual(record["candidate_sha256"], candidate_hash)
        self.assertEqual(record["rustc_version"], "rustc 1.100.1 (test)")
        with self.assertRaisesRegex(ValueError, "does not match"):
            parse_candidate_build_record(line, "x86-64")
        with self.assertRaisesRegex(ValueError, "exactly one"):
            parse_candidate_build_record(line + "\n" + line, "znver2")

    def test_allocator_build_record_binds_secure_feature_compiler_and_staged_hashes(self):
        default_hash = "a" * 64
        candidate_hash = "b" * 64
        data = (
            "RYNIT_COMPARE_ALLOCATOR_CANDIDATE_READY allocator=mimalloc-secure "
            "rustc=rustc_1.100.1_(test) cc=16.1.1 default_sha256=" + default_hash
            + " candidate_sha256=" + candidate_hash + "\n"
            "RYNIT_COMPARE_ALLOCATOR_CANDIDATE_STAGED allocator=mimalloc-secure "
            "default_sha256=" + default_hash + " candidate_sha256=" + candidate_hash + "\n"
        )
        record = parse_candidate_allocator_build_record(data, "mimalloc-secure")
        self.assertEqual(record["candidate_allocator"], "mimalloc-secure")
        self.assertEqual(record["rustc_version"], "rustc 1.100.1 (test)")
        self.assertEqual(record["c_compiler_version"], "16.1.1")
        self.assertEqual(record["default_sha256"], default_hash)
        self.assertEqual(record["candidate_sha256"], candidate_hash)
        mismatched = data.replace(
            "candidate_sha256=" + candidate_hash,
            "candidate_sha256=" + "c" * 64,
            1,
        )
        with self.assertRaisesRegex(ValueError, "hashes do not match"):
            parse_candidate_allocator_build_record(mismatched, "mimalloc-secure")
        with self.assertRaisesRegex(ValueError, "build and staging marker"):
            parse_candidate_allocator_build_record(data.splitlines()[0], "mimalloc-secure")


class PairedBootTests(unittest.TestCase):
    def test_readiness_marker_is_after_getty_and_workers(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            stage_compare(root)
            units = root / "rynit"
            target = (units / "compare.target").read_text()
            ready = (units / "ready.service").read_text()
            getty = (units / "getty.service").read_text()
            shutdown = (units / "shutdown.service").read_text()
            self.assertIn("Requires=ready.service", target)
            self.assertIn("Requires=getty.service a.service b.service c.service", ready)
            self.assertNotIn("report.service", getty)
            self.assertIn("Requires=ready.service", shutdown)

            dinit_target = (root / "dinit" / "compare").read_text()
            dinit_ready = (root / "dinit" / "ready").read_text()
            self.assertIn("depends-on = ready", dinit_target)
            self.assertIn("depends-on = getty", dinit_ready)

    def test_readiness_gate_is_staged_for_supported_competitors(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            stage_compare(root, rival="systemd")
            systemd_target = (root / "systemd" / "compare.target").read_text()
            systemd_ready = (root / "systemd" / "compare-ready.service").read_text()
            self.assertIn("Requires=compare-ready.service", systemd_target)
            self.assertIn("After=compare-getty.service compare-a.service compare-b.service compare-c.service", systemd_ready)

        for rival in ("s6", "openrc", "runit"):
            with TemporaryDirectory() as temporary:
                root = Path(temporary)
                stage_compare(root, rival=rival)
                if rival == "s6":
                    bundle = root / "s6" / "compare" / "contents.d"
                    self.assertTrue((bundle / "ready").is_file())
                elif rival == "openrc":
                    ready = (root / "openrc" / "compare-ready").read_text()
                    self.assertIn("compare-getty compare-a compare-b compare-c", ready)
                else:
                    ready = (root / "runit" / "services" / "ready" / "run").read_text()
                    self.assertIn("compare-boot await getty a b c", ready)
                    self.assertIn(": >/run/rynit-compare/ready/ready", ready)

        for rival in ("busybox", "sysvinit", "shepherd", "finit"):
            with TemporaryDirectory() as temporary:
                root = Path(temporary)
                stage_compare(root, rival=rival)
                if rival == "busybox":
                    ready = (root / "busybox" / "ready").read_text()
                    self.assertIn("compare-boot await a b c getty", ready)
                    self.assertIn("service-ready busybox", ready)
                    self.assertIn("compare-boot report", ready)
                    self.assertIn("worker a init-notify", (root / "busybox" / "worker").read_text())
                    self.assertIn("compare-boot await a b", (root / "busybox" / "worker").read_text())
                    self.assertIn("compare_shutdown=1", (root / "busybox" / "shutdown-watch").read_text())
                    self.assertIn("compare-boot shutdown", (root / "busybox" / "shutdown-watch").read_text())
                    self.assertIn("::once:/usr/lib/rynit/busybox/ready", (root / "busybox" / "inittab").read_text())
                elif rival == "sysvinit":
                    ready = (root / "sysvinit" / "ready").read_text()
                    self.assertIn("compare-boot await a b c getty", ready)
                    self.assertIn("service-ready sysvinit", ready)
                    self.assertIn("compare-boot report", ready)
                    self.assertIn("worker a init-notify", (root / "sysvinit" / "worker").read_text())
                    self.assertIn("compare_shutdown=1", (root / "sysvinit" / "shutdown-watch").read_text())
                    self.assertIn("compare-boot shutdown", (root / "sysvinit" / "shutdown-watch").read_text())
                    self.assertIn("rd:3:once:/usr/lib/rynit/sysvinit/ready", (root / "sysvinit" / "inittab").read_text())
                    self.assertIn("/usr/lib/rynit/sysvinit/shutdown", (root / "sysvinit" / "inittab").read_text())
                elif rival == "shepherd":
                    worker = (root / "shepherd" / "worker").read_text()
                    self.assertIn("compare-boot await a b c getty", worker)
                    self.assertIn("service-ready shepherd", worker)
                    self.assertIn("compare-boot report", worker)
                    self.assertIn("worker a init-notify", worker)
                else:
                    self.assertIn("mark pid1-ready finit", (root / "finit" / "sysinit").read_text())
                    self.assertIn("compare-boot report", (root / "finit" / "finit.conf").read_text())

    def test_readiness_parser_accepts_all_comparison_manager_names(self):
        for manager in ("dinit", "s6", "openrc", "runit", "systemd", "busybox", "sysvinit", "shepherd", "finit"):
            record = (
                f"RYNIT_COMPARE_READY manager={manager} entry_ns=1000000000 ready_ns=1030000000 "
                "pid1_rss_kib=900 pid1_pss_kib=300 workers=20,21,22"
            ).encode()
            self.assertEqual(read_ready(record, manager)["manager_to_ready_ms"], 30)

    def test_paired_rank_interval_and_direction(self):
        summary = describe_paired(list(range(-15, 15)))
        self.assertEqual(summary["median_rank_interval_95"], [-6, 5])
        self.assertEqual(
            (summary["first_lower"], summary["equal"], summary["first_higher"]),
            (15, 1, 14),
        )
        self.assertIsNone(describe_paired([1, 2, 3, 4, 5])["median_rank_interval_95"])
        self.assertIsNone(describe_paired([]))

    def test_only_complete_expected_manager_record_is_valid(self):
        valid = (b"\r\nRYNIT_COMPARE_READY manager=rynit entry_ns=1000000000 ready_ns=1030000000 "
                 b"pid1_rss_kib=2950 pid1_pss_kib=1410 workers=20,21,22\r\n")
        self.assertEqual(read_ready(valid, "rynit")["manager_to_ready_ms"], 30)
        with self.assertRaisesRegex(ValueError, "exactly one"):
            read_ready(valid[:85], "rynit")
        with self.assertRaisesRegex(ValueError, "identity"):
            read_ready(valid, "dinit")
        with self.assertRaisesRegex(ValueError, "worker PIDs"):
            read_ready(valid.replace(b"20,21,22", b"20,21,21"), "rynit")

    def test_perf_counter_record_requires_all_unique_nonnegative_values(self):
        record = (
            b"RYNIT_COMPARE_PERF cycles=100 instructions=80 cache-misses=7 "
            b"context-switches=4 page-faults=3\r\n"
        )
        self.assertEqual(read_perf_counters(record)["perf_counters"], {
            "cycles": 100,
            "instructions": 80,
            "cache-misses": 7,
            "context-switches": 4,
            "page-faults": 3,
        })
        with self.assertRaisesRegex(ValueError, "exactly one"):
            read_perf_counters(record + record)
        with self.assertRaisesRegex(ValueError, "exactly one"):
            read_perf_counters(record.replace(b"cache-misses=7 ", b""))
        with self.assertRaisesRegex(ValueError, "guest PMU counter collection failed: FIFO unavailable"):
            read_perf_counters(b"RYNIT_COMPARE_PERF_ERROR FIFO unavailable\r\n")

    def test_s6_aggregate_supervisor_metrics_are_validated(self):
        record = (b"RYNIT_COMPARE_READY manager=s6 entry_ns=1000000000 ready_ns=1030000000 "
                  b"pid1_rss_kib=900 pid1_pss_kib=300 workers=20,21,22 pid1_read_calls=2 "
                  b"build=installed supervisor_rss_kib=8600 supervisor_pss_kib=2100 supervisor_count=12")
        result = read_ready(record, "s6")
        self.assertEqual((result["supervisor_pss_kib"], result["supervisor_count"]), (2100, 12))
        with self.assertRaisesRegex(ValueError, "aggregate supervisor memory"):
            read_ready(record.replace(b"supervisor_count=12", b"supervisor_count=0"), "s6")

    def test_authenticated_launch_mode_is_parsed_from_readiness_record(self):
        record = (b"RYNIT_COMPARE_READY manager=rynit entry_ns=1000000000 ready_ns=1030000000 "
                  b"pid1_rss_kib=2950 pid1_pss_kib=1410 workers=20,21,22 "
                  b"pid1_read_calls=2 build=installed supervisor_rss_kib=3000 "
                  b"supervisor_pss_kib=1500 supervisor_count=1 launch=async")
        result = read_ready(record, "rynit")
        self.assertEqual(result["launch_mode"], "async")
        with self.assertRaisesRegex(ValueError, "exactly one"):
            read_ready(record.replace(b"launch=async", b"launch=unknown"), "rynit")

    def test_unit_timings_parse_crlf_and_unready_units(self):
        record = (
            b"RYNIT_COMPARE_BOOT_TIMING init_ms=2 target_ready_ms=- target=compare.target pid=1\r\n"
            b"RYNIT_COMPARE_UNIT_TIMING unit=loopback.service start_ms=1 ready_ms=18 state=active observed_runtime_us=16420\r\n"
            b"RYNIT_COMPARE_UNIT_TIMING unit=getty.service start_ms=- ready_ms=- state=waiting observed_runtime_us=-\r\n"
        )
        result = read_unit_timings(record)
        self.assertEqual(result["boot"][1], "-")
        self.assertEqual(result["units"][0]["ready_ms"], "18")
        self.assertEqual(result["units"][0]["observed_runtime_us"], 16420)
        self.assertEqual(result["units"][1]["state"], "waiting")
        with self.assertRaisesRegex(ValueError, "per-unit timing"):
            read_unit_timings(record.replace(b"RYNIT_COMPARE_UNIT_TIMING", b"INVALID"))

    def test_only_complete_pairs_contribute_to_paired_statistics(self):
        rynit = {"error": None, **{field: 10 for field in METRICS}}
        dinit = {"error": None, **{field: 8 for field in METRICS}}
        summary = summarize([{"rynit": rynit, "dinit": dinit}, {"rynit": rynit, "dinit": {"error": "timeout"}}])
        self.assertEqual(summary["completed_pairs"], 1)
        self.assertEqual(summary["failed_attempts"], {"rynit": 0, "dinit": 1})
        self.assertEqual(summary["paired_rynit_minus_dinit"]["manager_to_ready_ms"]["median"], 2)

    def test_paired_guest_pmu_counters_are_summarized_separately(self):
        rynit = {"error": None, **{field: 10 for field in METRICS},
                 "perf_counters": {"cycles": 100, "instructions": 80, "cache-misses": 5,
                                   "context-switches": 3, "page-faults": 2}}
        dinit = {"error": None, **{field: 9 for field in METRICS},
                 "perf_counters": {"cycles": 120, "instructions": 90, "cache-misses": 7,
                                   "context-switches": 4, "page-faults": 3}}
        summary = summarize([{"rynit": rynit, "dinit": dinit}])
        self.assertEqual(summary["perf_counters"]["rynit"]["cycles"]["median"], 100)
        self.assertEqual(summary["paired_perf_counters"]["cycles"]["median"], -20)
