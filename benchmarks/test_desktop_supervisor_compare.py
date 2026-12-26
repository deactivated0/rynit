from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from desktop_supervisor_compare import (
    METRICS,
    RIVAL_LABELS,
    RIVALS,
    boot_files_match,
    kvm_accessible,
    collect_pair,
    paired_delta,
    paired_rows,
    pending_attempts,
    readiness_outcome,
    render_readme,
    root_images_have_matched_storage,
    supervisor_boot_images,
)


def sample(supervisor, pair, order, desktop, login):
    return {
        "supervisor": supervisor,
        "pair": pair,
        "pair_order": order,
        "desktop_ready_ms": desktop,
        "authenticated_to_desktop_ready_ms": login,
        "qemu_status": 0,
        "error": None,
    }


class DesktopSupervisorComparisonTests(unittest.TestCase):
    def setUp(self):
        self.rows = [
            sample("rynit", 1, "rynit,openrc", 20_000, 7_000),
            sample("openrc", 1, "rynit,openrc", 21_000, 7_500),
            sample("openrc", 2, "openrc,rynit", 22_000, 8_000),
            sample("rynit", 2, "openrc,rynit", 20_500, 7_200),
        ]

    def test_openrc_pairing_uses_counterbalanced_order_and_expected_supervisors(self):
        pairs = paired_rows(self.rows, 2, "openrc")
        self.assertEqual(len(pairs), 2)
        self.assertEqual(set(pairs[0]), {"rynit", "openrc"})
        self.assertEqual(pairs[1]["openrc"]["pair_order"], "openrc,rynit")

    def test_s6_is_a_supported_counterbalanced_desktop_rival(self):
        rows = [
            sample("rynit", 1, "rynit,s6", 20_000, 7_000),
            sample("s6", 1, "rynit,s6", 21_000, 7_500),
            sample("s6", 2, "s6,rynit", 22_000, 8_000),
            sample("rynit", 2, "s6,rynit", 20_500, 7_200),
        ]
        self.assertIn("s6", RIVALS)
        self.assertEqual(RIVAL_LABELS["s6"], "s6-linux-init/s6-rc")
        pairs = paired_rows(rows, 2, "s6")
        self.assertEqual(len(pairs), 2)
        self.assertEqual(pairs[1]["s6"]["pair_order"], "s6,rynit")
        delta = paired_delta(pairs, "desktop_ready_ms", seed=97, rival="s6")
        self.assertEqual(delta["unit"], "ms, s6-linux-init/s6-rc minus Rynit")

    def test_runit_is_a_supported_counterbalanced_desktop_rival(self):
        rows = [
            sample("rynit", 1, "rynit,runit", 20_000, 7_000),
            sample("runit", 1, "rynit,runit", 21_000, 7_500),
            sample("runit", 2, "runit,rynit", 22_000, 8_000),
            sample("rynit", 2, "runit,rynit", 20_500, 7_200),
        ]
        self.assertIn("runit", RIVALS)
        self.assertEqual(RIVAL_LABELS["runit"], "Artix runit")
        pairs = paired_rows(rows, 2, "runit")
        self.assertEqual(len(pairs), 2)
        self.assertEqual(pairs[1]["runit"]["pair_order"], "runit,rynit")
        delta = paired_delta(pairs, "desktop_ready_ms", seed=97, rival="runit")
        self.assertEqual(delta["unit"], "ms, Artix runit minus Rynit")

    def test_systemd_arch_root_is_a_supported_counterbalanced_desktop_rival(self):
        rows = [
            sample("rynit", 1, "rynit,systemd", 20_000, 7_000),
            sample("systemd", 1, "rynit,systemd", 21_000, 7_500),
            sample("systemd", 2, "systemd,rynit", 22_000, 8_000),
            sample("rynit", 2, "systemd,rynit", 20_500, 7_200),
        ]
        self.assertIn("systemd", RIVALS)
        self.assertIn("Arch root", RIVAL_LABELS["systemd"])
        pairs = paired_rows(rows, 2, "systemd")
        self.assertEqual(len(pairs), 2)
        self.assertEqual(pairs[1]["systemd"]["pair_order"], "systemd,rynit")
        delta = paired_delta(pairs, "desktop_ready_ms", seed=97, rival="systemd")
        self.assertEqual(delta["unit"], f"ms, {RIVAL_LABELS['systemd']} minus Rynit")

    def test_systemd_pair_uses_separate_root_and_shared_artix_boot_files(self):
        artix_root = Path("vm/state/artix.qcow2")
        arch_root = Path("vm/state/arch-systemd.qcow2")
        self.assertEqual(
            supervisor_boot_images("systemd", artix_root, arch_root),
            (arch_root, artix_root),
        )
        self.assertEqual(supervisor_boot_images("rynit", artix_root, arch_root), (artix_root, None))
        with self.assertRaisesRegex(ValueError, "separate Arch-root"):
            supervisor_boot_images("systemd", artix_root)

    def test_systemd_pair_requires_byte_identical_kernel_and_initramfs(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            first_kernel, first_initramfs = root / "k1", root / "i1"
            same_kernel, same_initramfs = root / "k2", root / "i2"
            first_kernel.write_bytes(b"kernel")
            first_initramfs.write_bytes(b"initramfs")
            same_kernel.write_bytes(b"kernel")
            same_initramfs.write_bytes(b"initramfs")
            self.assertTrue(boot_files_match(first_kernel, first_initramfs, same_kernel, same_initramfs))
            same_initramfs.write_bytes(b"different initramfs")
            self.assertFalse(boot_files_match(first_kernel, first_initramfs, same_kernel, same_initramfs))

    def test_systemd_pair_requires_standalone_images_with_equal_virtual_disk_size(self):
        artix = [{"virtual_size": 12 * 1024**3}]
        systemd = [{"virtual_size": 12 * 1024**3}]
        self.assertTrue(root_images_have_matched_storage(artix, systemd))
        self.assertFalse(root_images_have_matched_storage(artix, systemd + systemd))
        self.assertFalse(root_images_have_matched_storage(artix, [{"virtual_size": 4 * 1024**3}]))

    def test_competitive_comparison_preflight_requires_usable_kvm(self):
        with patch("desktop_supervisor_compare.os.open", side_effect=PermissionError):
            self.assertFalse(kvm_accessible())
        with (
            patch("desktop_supervisor_compare.os.open", return_value=27),
            patch("desktop_supervisor_compare.os.close") as close,
        ):
            self.assertTrue(kvm_accessible())
        close.assert_called_once_with(27)

    def test_openrc_delta_sign_and_counts_are_rival_relative(self):
        pairs = paired_rows(self.rows, 2, "openrc")
        delta = paired_delta(pairs, "desktop_ready_ms", seed=97, rival="openrc")
        self.assertEqual(delta["unit"], "ms, OpenRC minus Rynit")
        self.assertEqual(delta["median_difference_ms"], 1_250)
        self.assertEqual(delta["openrc_faster_pairs"], 0)
        self.assertEqual(delta["rynit_faster_pairs"], 2)

    def test_pair_rejects_failed_attempt_and_wrong_pair_order(self):
        rows = list(self.rows)
        rows[1] = {**rows[1], "error": "desktop readiness failed"}
        self.assertIsNone(collect_pair(rows, 1, "rynit", "openrc", ("rynit", "openrc")))
        self.assertIsNone(collect_pair(self.rows, 1, "openrc", "rynit", ("rynit", "openrc")))

    def test_resume_starts_at_first_missing_sample_without_repeating_saved_boots(self):
        saved = self.rows + [sample("rynit", 3, "rynit,openrc", 19_500, 6_800)]
        pending = pending_attempts(saved, 4, "openrc")
        self.assertEqual(
            pending,
            [
                (3, "openrc", "rynit,openrc"),
                (4, "openrc", "openrc,rynit"),
                (4, "rynit", "openrc,rynit"),
            ],
        )

    def test_openrc_readme_discloses_fixture_adapters_and_gpu_scope(self):
        profiles = {
            supervisor: {
                metric: {"median": 20_000.0}
                for metric in METRICS
            }
            | {"desktop_rss_kib": None, "desktop_pss_kib": None, "desktop_threads": None}
            for supervisor in ("rynit", "openrc")
        }
        summary = {
            "complete_pairs": 1,
            "failures": 0,
            "interrupted_attempts": 1,
            "excluded_attempts": 2,
            "profiles": profiles,
            "paired_differences": {
                metric: {
                    "median_difference_ms": 500.0,
                    "bootstrap_median_interval_95_ms": None,
                }
                for metric in METRICS
            },
        }
        config = {
            "rival": "openrc",
            "requested_pairs": 1,
            "vcpus": 4,
            "memory_mib": 4096,
            "seed": 97,
            "timeout_seconds": 120,
            "image": "vm/state/artix-image.qcow2",
        }
        with TemporaryDirectory() as temporary:
            output = Path(temporary) / "README.md"
            render_readme(output, config, summary)
            report = output.read_text()
        self.assertIn("Rynit vs OpenRC", report)
        self.assertIn("benchmark-only `root` and `fsck` providers", report)
        self.assertIn("No GPU gaming test was run", report)
        self.assertIn("one interrupted VM trace was archived and excluded from the valid sample count", report)
        self.assertIn("2 earlier samples were archived and excluded", report)
        self.assertIn("--rival openrc", report)
        self.assertNotIn("Dinit median", report)

    def test_s6_readme_discloses_native_services_and_initramfs_adapter(self):
        profiles = {
            supervisor: {
                metric: {"median": 20_000.0}
                for metric in METRICS
            }
            | {"desktop_rss_kib": None, "desktop_pss_kib": None, "desktop_threads": None}
            for supervisor in ("rynit", "s6")
        }
        summary = {
            "complete_pairs": 1,
            "failures": 0,
            "interrupted_attempts": 0,
            "excluded_attempts": 0,
            "profiles": profiles,
            "paired_differences": {
                metric: {
                    "median_difference_ms": 500.0,
                    "bootstrap_median_interval_95_ms": None,
                }
                for metric in METRICS
            },
        }
        config = {
            "rival": "s6",
            "requested_pairs": 1,
            "vcpus": 4,
            "memory_mib": 4096,
            "seed": 97,
            "timeout_seconds": 120,
            "image": "vm/state/artix-image.qcow2",
        }
        with TemporaryDirectory() as temporary:
            output = Path(temporary) / "README.md"
            render_readme(output, config, summary)
            report = output.read_text()
        self.assertIn("Rynit vs s6-linux-init/s6-rc", report)
        self.assertIn("signature-verified Artix `s6-scripts`", report)
        self.assertIn("`tmpfiles-dev` is a recorded no-op", report)
        self.assertIn("`s6-rc-compile` generates the native `dbus` and `udevd` pipeline bundles", report)
        self.assertIn("No GPU gaming test was run", report)

    def test_runit_readme_discloses_signed_native_service_packages_and_scope(self):
        profiles = {
            supervisor: {
                metric: {"median": 20_000.0}
                for metric in METRICS
            }
            | {"desktop_rss_kib": None, "desktop_pss_kib": None, "desktop_threads": None}
            for supervisor in ("rynit", "runit")
        }
        summary = {
            "complete_pairs": 1,
            "failures": 0,
            "interrupted_attempts": 0,
            "excluded_attempts": 0,
            "profiles": profiles,
            "paired_differences": {
                metric: {
                    "median_difference_ms": 500.0,
                    "bootstrap_median_interval_95_ms": None,
                }
                for metric in METRICS
            },
        }
        config = {
            "rival": "runit",
            "requested_pairs": 1,
            "vcpus": 4,
            "memory_mib": 4096,
            "seed": 97,
            "timeout_seconds": 120,
            "image": "vm/state/artix-image.qcow2",
        }
        with TemporaryDirectory() as temporary:
            output = Path(temporary) / "README.md"
            render_readme(output, config, summary)
            report = output.read_text()
        self.assertIn("Rynit vs Artix runit", report)
        self.assertIn("signature-verified Artix `runit`, `runit-rc`, `dbus-runit`, and `elogind-runit`", report)
        self.assertIn("extracted without registering a competing init-rc provider", report)
        self.assertIn("No GPU gaming test was run", report)

    def test_systemd_readme_discloses_arch_root_and_shared_kernel(self):
        profiles = {
            supervisor: {
                metric: {"median": 20_000.0}
                for metric in METRICS
            }
            | {"desktop_rss_kib": None, "desktop_pss_kib": None, "desktop_threads": None}
            for supervisor in ("rynit", "systemd")
        }
        summary = {
            "complete_pairs": 1,
            "failures": 0,
            "interrupted_attempts": 0,
            "excluded_attempts": 0,
            "profiles": profiles,
            "paired_differences": {
                metric: {
                    "median_difference_ms": 500.0,
                    "bootstrap_median_interval_95_ms": None,
                }
                for metric in METRICS
            },
        }
        config = {
            "rival": "systemd",
            "requested_pairs": 1,
            "vcpus": 4,
            "memory_mib": 4096,
            "seed": 97,
            "timeout_seconds": 120,
            "image": "vm/state/artix-desktop.qcow2",
            "systemd_image": "vm/state/arch-desktop.qcow2",
        }
        with TemporaryDirectory() as temporary:
            output = Path(temporary) / "README.md"
            render_readme(output, config, summary)
            report = output.read_text()
        self.assertIn("Rynit vs systemd (Arch root)", report)
        self.assertIn("separate systemd Arch root", report)
        self.assertIn("byte-identical Artix kernel and initramfs files", report)
        self.assertIn("unavoidable distribution difference", report)
        self.assertIn("Root filesystems differ because systemd is not an Artix-supported init choice", report)
        self.assertIn("--systemd-image vm/state/arch-desktop.qcow2", report)
        self.assertIn("No GPU gaming test was run", report)


if __name__ == "__main__":
    unittest.main()
