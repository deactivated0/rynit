import os
import subprocess
import sys
import tempfile
import unittest
from types import SimpleNamespace
from unittest.mock import patch
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab


def outside_games2_dir():
    games2_device = lab.SOURCE_STATE.resolve().stat().st_dev
    for candidate in (Path.home(), Path("/tmp")):
        if candidate.is_dir() and candidate.stat().st_dev != games2_device:
            return candidate
    raise unittest.SkipTest("no existing directory on a filesystem outside Games2")


class LabStateTests(unittest.TestCase):
    def test_marked_json_report_accepts_a_login_prompt_on_the_json_line(self):
        report = '{"target":"smoke.target","ready":true}'
        payload = f"Artix Linux (ttyS0)\nrynit-lab login: {report}\nnext console line"
        self.assertEqual(lab.extract_json_document(payload), report)

    def test_marked_json_report_rejects_a_payload_without_a_complete_object(self):
        with self.assertRaisesRegex(ValueError, "marked JSON report was malformed"):
            lab.extract_json_document("login prompt: {incomplete")

    def test_build_script_keeps_cache_and_override_paths_on_workspace_filesystem(self):
        with tempfile.TemporaryDirectory(dir=lab.SOURCE_STATE) as temporary:
            state = Path(temporary) / "state"
            env = os.environ.copy()
            env.update({
                "RYNIT_LAB_STATE": str(state),
                "TMPDIR": str(state / "tmp"),
                "XDG_CACHE_HOME": str(state / "cache"),
                "CARGO_HOME": str(state / "cargo-home"),
                "CARGO_TARGET_DIR": str(state / "target"),
            })
            for variable in ("RYNIT_PGO_RAW_DIR", "RYNIT_PGO_DATA"):
                env.pop(variable, None)
            script = lab.ROOT / "scripts" / "build.sh"

            result = subprocess.run(
                ["bash", str(script), "check-storage"],
                cwd=lab.ROOT,
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            for path in (state / "tmp", state / "cache", state / "cargo-home"):
                self.assertIn(str(path.resolve()), result.stdout)

            outside = outside_games2_dir()
            for variable in (
                "RYNIT_LAB_STATE",
                "TMPDIR",
                "XDG_CACHE_HOME",
                "CARGO_HOME",
                "CARGO_TARGET_DIR",
                "RYNIT_PGO_RAW_DIR",
                "RYNIT_PGO_DATA",
            ):
                invalid_path = outside / f"rynit-build-path-guard-{os.getpid()}-{variable}"
                rejected_env = env.copy()
                rejected_env[variable] = str(invalid_path)
                rejected = subprocess.run(
                    ["bash", str(script), "check-storage"],
                    cwd=lab.ROOT,
                    env=rejected_env,
                    capture_output=True,
                    text=True,
                )
                self.assertNotEqual(rejected.returncode, 0, variable)
                self.assertIn("must stay on the workspace filesystem", rejected.stderr)
                self.assertFalse(invalid_path.exists(), variable)

            rejected_target = subprocess.run(
                ["bash", str(script), "check-storage", "--target-dir", str(outside / "rynit-cli-target")],
                cwd=lab.ROOT,
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(rejected_target.returncode, 0)
            self.assertIn("Cargo --target-dir override", rejected_target.stderr)
            self.assertFalse((outside / "rynit-cli-target").exists())

            rejected_target_equals = subprocess.run(
                [
                    "bash",
                    str(script),
                    "check-storage",
                    f"--target-dir={outside / 'rynit-cli-equals-target'}",
                ],
                cwd=lab.ROOT,
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(rejected_target_equals.returncode, 0)
            self.assertIn("Cargo --target-dir override", rejected_target_equals.stderr)
            self.assertFalse((outside / "rynit-cli-equals-target").exists())

    def test_vm_state_override_on_another_filesystem_is_rejected_before_writes(self):
        temporary = outside_games2_dir() / "rynit-test-state-do-not-create"
        previous_state = lab.STATE
        lab.STATE = temporary
        try:
            with self.assertRaisesRegex(RuntimeError, "must stay on Games2"):
                lab.env()
            self.assertFalse((temporary / "tmp").exists())
            self.assertFalse((temporary / "cache").exists())
        finally:
            lab.STATE = previous_state

    def test_provision_refuses_low_space_before_iso_extraction_or_disk_creation(self):
        with tempfile.TemporaryDirectory(dir=lab.SOURCE_STATE) as temporary:
            root = Path(temporary)
            previous_state = lab.STATE
            lab.STATE = root
            output = root / "space-check.qcow2"
            try:
                options = SimpleNamespace(output=output, iso=root / "missing.iso")
                with patch("lab.shutil.disk_usage", return_value=type("Usage", (), {"free": 1})()), \
                        patch.object(lab, "prepare_iso") as prepare_iso:
                    with self.assertRaisesRegex(RuntimeError, "needs at least 15.0 GiB free"):
                        lab.provision(options)
                    prepare_iso.assert_not_called()
                self.assertFalse(output.exists())
                self.assertFalse((root / "space-check.provisioning.qcow2").exists())
            finally:
                lab.STATE = previous_state

    def test_guest_build_archive_sources_are_present(self):
        missing = [
            name for name in lab.GUEST_BUILD_SOURCES if not (lab.ROOT / name).exists()
        ]
        self.assertEqual(missing, [])

    def test_manager_test_build_stages_rynalyze_for_postdeploy_verification(self):
        build_script = (lab.ROOT / "vm" / "guest-build.sh").read_text()
        self.assertIn("--bin rynalyze", build_script)
        self.assertIn(
            'install -m755 "$cargo_target_dir/debug/rynalyze" /usr/bin/rynalyze',
            build_script,
        )

    def test_reexec_fixture_refresh_stages_test_binary_and_service_units(self):
        with tempfile.TemporaryDirectory(dir=lab.SOURCE_STATE) as temporary:
            root = Path(temporary)
            stage = root / "stage"
            stage.mkdir()
            target = root / "release"
            examples = target / "examples"
            examples.mkdir(parents=True)
            (target / "rynit").write_bytes(b"feature-enabled rynit")
            for fixture in ("lab-fixture", "schedule-work", "pam-session"):
                (examples / fixture).write_bytes(fixture.encode())
            options = SimpleNamespace(
                refresh_fixtures=True,
                vm_reexec_test=True,
                install_optional_packages=None,
                rebuild_artix_package=False,
                install_packages=None,
                build_in_guest=False,
                desktop_guest=False,
                compare_guest=False,
                desktop_openrc=False,
                desktop_s6=False,
                desktop_runit=False,
            )

            lab.stage_deploy(stage, options, target)

            self.assertTrue((stage / "reexec-test-binary").is_file())
            self.assertTrue((stage / "fixture-reexec-system-units").is_file())
            self.assertEqual((stage / "bin/rynit").read_bytes(), b"feature-enabled rynit")
            self.assertTrue((stage / "system/reexec-live.target").is_file())

    def test_deploy_checks_image_and_build_headroom_before_cargo(self):
        with tempfile.TemporaryDirectory(dir=lab.SOURCE_STATE) as temporary:
            root = Path(temporary)
            previous_state = lab.STATE
            lab.STATE = root
            base = root / "base.qcow2"
            base.write_bytes(b"test base")
            try:
                options = SimpleNamespace(
                    base=base,
                    output=root / "output.qcow2",
                    with_extras=None,
                    debug_manager_audit=False,
                    vm_reexec_test=False,
                    desktop_guest=False,
                    compare_candidate=None,
                    compare_rival=None,
                    compare_graph=False,
                    compare_guest=False,
                    compare_extra_units=0,
                    refresh_fixtures=False,
                    rebuild_artix_package=False,
                    install_packages=None,
                    install_optional_packages=None,
                    build_in_guest=False,
                    linked=False,
                    compress=False,
                    epoll_diagnostics=False,
                )
                with patch("lab.shutil.disk_usage", return_value=type("Usage", (), {"free": 1})()), \
                        patch.object(lab, "cargo_target") as cargo_target:
                    with self.assertRaisesRegex(RuntimeError, "needs at least 12.0 GiB free"):
                        lab.deploy(options)
                    cargo_target.assert_not_called()
                self.assertFalse(options.output.exists())
                self.assertEqual(sorted(path.name for path in root.iterdir()), ["base.qcow2"])
            finally:
                lab.STATE = previous_state

    def test_artix_package_rebuild_rejects_full_build_and_comparison_combinations(self):
        with tempfile.TemporaryDirectory(dir=lab.SOURCE_STATE) as temporary:
            root = Path(temporary)
            previous_state = lab.STATE
            lab.STATE = root
            base = root / "base.qcow2"
            base.write_bytes(b"test base")
            shared = dict(
                base=base,
                output=root / "output.qcow2",
                with_extras=None,
                debug_manager_audit=False,
                vm_reexec_test=False,
                desktop_guest=False,
                desktop_openrc=False,
                desktop_s6=False,
                desktop_runit=False,
                compare_candidate=None,
                compare_rival=None,
                compare_graph=False,
                compare_guest=False,
                compare_extra_units=0,
                refresh_fixtures=False,
                rebuild_artix_package=True,
                install_packages=None,
                install_optional_packages=None,
                linked=False,
                compress=False,
                epoll_diagnostics=False,
            )
            try:
                full_build = SimpleNamespace(**shared, build_in_guest=True)
                full_build.with_extras = "artix"
                with self.assertRaisesRegex(RuntimeError, "cannot be combined with --rebuild-artix-package"):
                    lab.deploy(full_build)

                comparison = SimpleNamespace(**shared, build_in_guest=False)
                comparison.compare_guest = True
                with self.assertRaisesRegex(RuntimeError, "cannot be combined with comparison staging"):
                    lab.deploy(comparison)

                self.assertEqual(sorted(path.name for path in root.iterdir()), ["base.qcow2"])
            finally:
                lab.STATE = previous_state

    def test_zen2_comparison_requires_guest_build_before_creating_artifacts(self):
        with tempfile.TemporaryDirectory(dir=lab.SOURCE_STATE) as temporary:
            root = Path(temporary)
            previous_state = lab.STATE
            lab.STATE = root
            base = root / "base.qcow2"
            base.write_bytes(b"test base")
            try:
                options = SimpleNamespace(
                    base=base,
                    output=root / "output.qcow2",
                    with_extras=None,
                    debug_manager_audit=False,
                    vm_reexec_test=False,
                    desktop_guest=False,
                    compare_candidate=None,
                    compare_target_cpu="znver2",
                    compare_rival=None,
                    compare_graph=False,
                    compare_guest=True,
                    compare_extra_units=0,
                    refresh_fixtures=False,
                    rebuild_artix_package=False,
                    install_packages=None,
                    install_optional_packages=None,
                    build_in_guest=False,
                    linked=False,
                    compress=False,
                    epoll_diagnostics=False,
                )
                with patch.object(lab, "scratch_storage") as scratch_storage, \
                        patch.object(lab, "cargo_target") as cargo_target:
                    with self.assertRaisesRegex(RuntimeError, "requires --build-in-guest"):
                        lab.deploy(options)
                    scratch_storage.assert_not_called()
                    cargo_target.assert_not_called()
                self.assertFalse(options.output.exists())
                self.assertEqual(sorted(path.name for path in root.iterdir()), ["base.qcow2"])
            finally:
                lab.STATE = previous_state

    def test_systemd_compare_checks_headroom_before_downloading_or_building(self):
        with tempfile.TemporaryDirectory(dir=lab.SOURCE_STATE) as temporary:
            root = Path(temporary)
            previous_state = lab.STATE
            lab.STATE = root
            base = root / "base.qcow2"
            base.write_bytes(b"test base")
            try:
                options = SimpleNamespace(base=base, output=root / "systemd.qcow2")
                with patch("lab.shutil.disk_usage", return_value=SimpleNamespace(free=1)), \
                        patch.object(lab, "run") as run:
                    with self.assertRaisesRegex(RuntimeError, "needs at least 9.0 GiB free"):
                        lab.prepare_systemd(options)
                    run.assert_not_called()
                self.assertFalse(options.output.exists())
                self.assertEqual(sorted(path.name for path in root.iterdir()), ["base.qcow2"])
            finally:
                lab.STATE = previous_state

    def test_comparison_runtime_staging_copies_the_current_helper_and_bootstrap(self):
        with tempfile.TemporaryDirectory(dir=lab.SOURCE_STATE) as temporary:
            root = Path(temporary)
            helper = root / "compare-boot-source"
            helper.write_bytes(b"current compare-boot helper")
            seed = root / "seed"
            seed.mkdir()

            lab.stage_compare_runtime(seed, helper)

            self.assertEqual((seed / "compare-boot").read_bytes(), helper.read_bytes())
            self.assertEqual(
                (seed / "guest-compare-init.sh").read_bytes(),
                (lab.ROOT / "vm" / "guest-compare-init.sh").read_bytes(),
            )

    def test_comparison_build_selects_games2_zig_tools_when_host_tools_are_missing(self):
        with tempfile.TemporaryDirectory(dir=lab.SOURCE_STATE) as temporary:
            root = Path(temporary)
            for name in ("zig-cc-clippy.sh", "zig-ar.sh", "zig-ranlib.sh"):
                (root / name).write_text("#!/bin/sh\nexit 0\n")
            previous_source = lab.SOURCE_STATE
            lab.SOURCE_STATE = root
            try:
                with patch.object(lab, "env", return_value={"PATH": ""}), \
                        patch.object(lab.shutil, "which", return_value=None):
                    environment = lab.comparison_build_environment()
            finally:
                lab.SOURCE_STATE = previous_source

            self.assertEqual(environment["CC"], str(root / "zig-cc-clippy.sh"))
            self.assertEqual(
                environment["CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER"],
                str(root / "zig-cc-clippy.sh"),
            )
            self.assertEqual(environment["AR"], str(root / "zig-ar.sh"))
            self.assertEqual(environment["RANLIB"], str(root / "zig-ranlib.sh"))

    def test_legacy_comparison_guest_preparers_install_current_runtime_helpers(self):
        cases = {
            "guest-compare-busybox-prepare.sh": (
                'install -m755 "$seed/compare-boot" /usr/lib/rynit/compare-boot',
                'install -m755 "$seed/guest-compare-init.sh" /usr/lib/rynit/guest-compare-init.sh',
                '{sysinit,ready,worker,getty,shutdown-watch,shutdown-final}',
            ),
            "guest-compare-sysvinit-prepare.sh": (
                'install -m755 /run/rynit-seed/compare-boot /usr/lib/rynit/compare-boot',
                'install -m755 /run/rynit-seed/guest-compare-init.sh /usr/lib/rynit/guest-compare-init.sh',
                '{sysinit,worker,ready,getty,shutdown-watch,shutdown-final}',
            ),
            "guest-compare-shepherd-prepare.sh": (
                'install -m755 "$seed/compare-boot" /usr/lib/rynit/compare-boot',
                'install -m755 "$seed/guest-compare-init.sh" /usr/lib/rynit/guest-compare-init.sh',
            ),
            "guest-compare-finit-prepare.sh": (
                'install -m755 "$build/target/release/examples/compare-boot" /usr/lib/rynit/compare-boot',
                'install -m755 "$seed/guest-compare-init.sh" /usr/lib/rynit/guest-compare-init.sh',
                'bash "$seed/guest-compare-finit-tmpfiles.sh"',
            ),
            "guest-compare-finit-refresh.sh": (
                'bash /run/rynit-seed/guest-compare-finit-tmpfiles.sh',
            ),
            "guest-compare-finit-tmpfiles.sh": (
                'for name in home portables systemd-nspawn journal-nocow systemd-tmp systemd tpm2-tss-fapi; do',
                'mv -- "$config" "$config.rynlab-disabled"',
                "q=directory",
            ),
        }
        for name, expected_lines in cases.items():
            with self.subTest(name=name):
                source = (lab.ROOT / "vm" / name).read_text()
                for expected in expected_lines:
                    self.assertIn(expected, source)

        source = (lab.ROOT / "vm" / "lab.py").read_text()
        self.assertGreaterEqual(source.count('shutil.copy2(ROOT / "vm/guest-compare-finit-tmpfiles.sh", path)'), 2)
        for name in ("prepare_systemd", "prepare_busybox", "prepare_sysvinit", "prepare_shepherd"):
            with self.subTest(preparer=name):
                self.assertIn(f"def {name}(options):", source)
        self.assertGreaterEqual(source.count("stage_compare_runtime(path, helper)"), 4)

    def test_vm_build_and_cache_paths_are_rejected_off_games2(self):
        temporary = outside_games2_dir() / "rynit-test-cache-do-not-create"
        with self.assertRaisesRegex(RuntimeError, "must stay on Games2"):
            lab.require_vm_storage_path(temporary / "cargo-target", "VM build cache")

    def test_legacy_vm_cache_must_resolve_to_games2_without_writing_to_home(self):
        with tempfile.TemporaryDirectory(dir=lab.SOURCE_STATE) as temporary:
            root = Path(temporary)
            home = root / "test-home"
            cache = home / ".cache"
            cache.mkdir(parents=True)
            legacy = cache / "rynit-vm"
            legacy.symlink_to(outside_games2_dir(), target_is_directory=True)
            with patch.object(lab.Path, "home", return_value=home):
                with self.assertRaisesRegex(RuntimeError, "legacy VM cache must stay on Games2"):
                    lab.validate_legacy_vm_cache()
            self.assertTrue(legacy.is_symlink())

    def test_standalone_fetchers_reject_off_games2_state_before_writing(self):
        scripts = (
            ("fetch-iso.sh", "[[ ! -e $state/artix.iso ]]"),
            ("fetch-qemu-artix.sh", "[[ ! -e $state/vendor ]]"),
            ("fetch-arch-bootstrap.sh", 'keys=$(mktemp -d "$cache/keyring.XXXXXXXX")'),
        )
        outside = outside_games2_dir()
        with tempfile.TemporaryDirectory(dir=lab.SOURCE_STATE) as temporary:
            root = Path(temporary)
            child_env = os.environ.copy()
            child_env.pop("RYNIT_LAB_STATE", None)
            for name, stop_marker in scripts:
                source = lab.ROOT / "vm" / name
                contents = source.read_text()
                self.assertIn(stop_marker, contents)
                body = contents.split(stop_marker, 1)[0]
                outside_target = outside / f"{source.stem}-must-not-be-created-{os.getpid()}"
                script_dir = root / source.stem / "state-link" / "vm"
                script_dir.mkdir(parents=True)
                (script_dir / name).write_text(body)
                (script_dir / "state").symlink_to(outside_target, target_is_directory=True)
                result = lab.subprocess.run(
                    ["bash", str(script_dir / name)], cwd=script_dir, env=child_env,
                    stdout=lab.subprocess.PIPE, stderr=lab.subprocess.STDOUT,
                    text=True, check=False,
                )
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertRegex(
                    result.stdout,
                    r"VM cache (?:directory must not be a symlink|must stay on the Games2 filesystem)",
                )
                self.assertFalse(outside_target.exists())

                for subdir in ("tmp", "cache"):
                    with self.subTest(script=name, subdir=subdir):
                        script_dir = root / source.stem / f"{subdir}-link" / "vm"
                        script_dir.mkdir(parents=True)
                        (script_dir / name).write_text(body)
                        state = script_dir / "state"
                        state.mkdir()
                        cache_root = state
                        if name == "fetch-arch-bootstrap.sh":
                            cache_root /= "arch-bootstrap"
                            cache_root.mkdir()
                        outside_mtime = outside.stat().st_mtime_ns
                        (cache_root / subdir).symlink_to(outside, target_is_directory=True)
                        result = lab.subprocess.run(
                            ["bash", str(script_dir / name)], cwd=script_dir, env=child_env,
                            stdout=lab.subprocess.PIPE, stderr=lab.subprocess.STDOUT,
                            text=True, check=False,
                        )
                        self.assertNotEqual(result.returncode, 0, result.stdout)
                        self.assertRegex(
                            result.stdout,
                            r"VM cache (?:directory must not be a symlink|must stay on the Games2 filesystem)",
                        )
                        self.assertEqual(outside.stat().st_mtime_ns, outside_mtime)

    def test_inherited_cargo_cache_and_build_paths_cannot_escape_games2(self):
        temporary = outside_games2_dir() / "rynit-test-cargo-do-not-create"
        for variable in ("CARGO_HOME", "CARGO_TARGET_DIR"):
            with self.subTest(variable=variable):
                with patch.dict(lab.os.environ, {variable: str(temporary)}):
                    with self.assertRaisesRegex(RuntimeError, "must stay on Games2"):
                        lab.env()

    def test_provisioned_service_timeouts_cover_extended_gaming_measurements(self):
        self.assertEqual(lab.provisioned_service_timeout("gaming", 45), 300)
        self.assertEqual(lab.provisioned_service_timeout("gaming", 300), 300)
        self.assertEqual(lab.provisioned_service_timeout("endurance", 45), 900)
        self.assertEqual(lab.provisioned_service_timeout("smoke", 45), 45)

    def test_gaming_frame_report_requires_all_alternating_profile_pairs(self):
        lines = []
        for pair in range(1, 31):
            for profile, p99 in (("balanced", 1100), ("performance", 900)):
                sample = {
                    "pair": pair,
                    "profile": profile,
                    "p50_ns": 100,
                    "p95_ns": 500,
                    "p99_ns": p99,
                    "checksum": 42,
                }
                lines.append("RYNIT_GAMING_FRAME_SAMPLE " + lab.json.dumps(sample))
        report = lab.verify_gaming_frame_samples("\n".join(lines))
        self.assertEqual(report["gaming_frame_pairs"], 30)
        self.assertEqual(report["performance_minus_balanced_p99_median_ns"], -200)
        self.assertEqual(report["performance_p99_lower_pairs"], 30)
        self.assertEqual(len(report["gaming_frame_samples"]), 60)

    def test_gaming_frame_report_rejects_incomplete_or_malformed_samples(self):
        with self.assertRaisesRegex(ValueError, "complete all 30 pairs"):
            lab.verify_gaming_frame_samples(
                'RYNIT_GAMING_FRAME_SAMPLE {"pair":1,"profile":"balanced",'
                '"p50_ns":1,"p95_ns":2,"p99_ns":3,"checksum":4}'
            )
        with self.assertRaisesRegex(ValueError, "invalid fields"):
            lab.verify_gaming_frame_samples(
                'RYNIT_GAMING_FRAME_SAMPLE {"pair":1,"profile":"latency",'
                '"p50_ns":1,"p95_ns":2,"p99_ns":3,"checksum":4}'
            )

    def test_artifacts_may_live_in_configured_state_or_existing_source_state(self):
        with tempfile.TemporaryDirectory(dir=lab.SOURCE_STATE) as temporary:
            root = Path(temporary)
            source = root / "source"
            alternate = root / "alternate"
            outside = root / "outside"
            source.mkdir()
            alternate.mkdir()
            outside.mkdir()
            previous_state, previous_source = lab.STATE, lab.SOURCE_STATE
            try:
                lab.STATE = alternate
                lab.SOURCE_STATE = source
                self.assertTrue(lab.is_state_child(alternate / "new.qcow2"))
                self.assertTrue(lab.is_state_child(source / "base.qcow2"))
                self.assertFalse(lab.is_state_child(alternate / "nested" / "new.qcow2"))
                self.assertFalse(lab.is_state_child(outside / "new.qcow2"))
            finally:
                lab.STATE, lab.SOURCE_STATE = previous_state, previous_source

    def test_environment_state_keeps_default_base_as_source_image(self):
        with tempfile.TemporaryDirectory(dir=lab.SOURCE_STATE) as temporary:
            root = Path(temporary)
            script = Path(lab.__file__)
            state = root / "alternate-state"
            result = lab.subprocess.run(
                [
                    sys.executable,
                    "-c",
                    "import runpy,sys; m=runpy.run_path(sys.argv[1]); "
                    "print(m['STATE']); print(m['BASE']); print(m['SOURCE_BASE'])",
                    str(script),
                ],
                check=True,
                capture_output=True,
                text=True,
                env={**lab.os.environ, "RYNIT_LAB_STATE": str(state)},
            )
            lines = result.stdout.splitlines()
            self.assertEqual(lines[0], str(state))
            self.assertEqual(lines[1], str(state / "artix.base.qcow2"))
            self.assertEqual(lines[2], str(lab.SOURCE_STATE / "artix.base.qcow2"))

    def test_report_paths_support_external_state_without_changing_workspace_paths(self):
        outside = outside_games2_dir() / "rynit-test-report-do-not-create" / "run.serial"
        self.assertEqual(lab.report_path(outside), str(outside.resolve()))
        inside = Path(lab.ROOT) / "vm" / "test-run.serial"
        self.assertEqual(lab.report_path(inside), "vm/test-run.serial")

    def test_alternate_state_keeps_default_cargo_builds_out_of_source_state(self):
        with tempfile.TemporaryDirectory(dir=lab.SOURCE_STATE) as temporary:
            root = Path(temporary)
            previous_state, previous_source = lab.STATE, lab.SOURCE_STATE
            try:
                lab.STATE = root / "alternate"
                lab.SOURCE_STATE = root / "source"
                lab.SOURCE_STATE.mkdir()
                with patch.dict(lab.os.environ, {}, clear=True):
                    self.assertEqual(lab.env()["CARGO_TARGET_DIR"], str((lab.STATE / "target").resolve()))
                with patch.dict(lab.os.environ, {"CARGO_TARGET_DIR": str(root / "explicit")}, clear=True):
                    self.assertEqual(lab.env()["CARGO_TARGET_DIR"], str((root / "explicit").resolve()))
            finally:
                lab.STATE, lab.SOURCE_STATE = previous_state, previous_source

    def test_failed_guest_test_artifacts_are_preserved_and_successful_ones_removed(self):
        with tempfile.TemporaryDirectory() as temporary:
            previous_state = lab.STATE
            lab.STATE = Path(temporary)
            failed = None
            try:
                with self.assertRaisesRegex(RuntimeError, "fixture failure"):
                    with lab.guest_test_artifacts("failed-") as directory:
                        failed = directory
                        (directory / "serial.log").write_text("failure evidence")
                        raise RuntimeError("fixture failure")
                self.assertEqual((failed / "serial.log").read_text(), "failure evidence")
                with lab.guest_test_artifacts("successful-") as directory:
                    successful = directory
                    (directory / "serial.log").write_text("pass")
                self.assertFalse(successful.exists())
            finally:
                lab.STATE = previous_state


if __name__ == "__main__":
    unittest.main()
