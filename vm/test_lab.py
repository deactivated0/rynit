import unittest
import sys
import json
import io
from pathlib import Path
import os
import tarfile
from tempfile import TemporaryDirectory
from types import SimpleNamespace
from unittest.mock import patch

from lab import FATAL, KERNEL_POWEROFF, READY, STATE, SerialLogin, clean_terminal, copy_file_atomic, copy_root_partition, copy_sparse, create_guest_source_archive, desktop_resources, display_manager_readiness, display_manager_reexec_readiness, enable_debug_assertions_for_manager, ensure_boot_files, env, extract_json_document, is_state_child, logging_test_scratch, parse_clone3_benchmark, parse_reexec_active_automount_state, parse_reexec_automount_refusal_state, parse_reexec_automount_state, parse_reexec_calendar_state, parse_reexec_child_exit_recovered, parse_reexec_failure_recovered, parse_reexec_full_run_state, parse_reexec_forking_identity, parse_reexec_identity, parse_reexec_multi_identity, parse_reexec_mount_state, parse_reexec_notify_identity, parse_reexec_path_state, parse_reexec_rollback_recovered, parse_reexec_socket_state, parse_reexec_swapfile_state, parse_reexec_timer_state, parse_reexec_zram_state, provisioned_service_timeout, qemu, scratch_storage, select_package_archives, shutdown_at_eof, shutdown_record, stage_deploy, supervise, systemd_desktop_package_set, test as lab_test, update_gaming_report, validate_package_archives, validate_qemu_arguments, verify_endurance_samples, verify_memory_profile, verify_reload_config_recovery, verify_restart_storm
from lab import guest_build_package_names
from lab import MANAGER_TEST_FILTERS


def outside_games2_dir():
    games2_device = STATE.resolve().stat().st_dev
    for candidate in (Path.home(), Path("/tmp")):
        if candidate.is_dir() and candidate.stat().st_dev != games2_device:
            return candidate
    raise unittest.SkipTest("no existing directory on a filesystem outside Games2")


class BootReadinessTests(unittest.TestCase):
    def test_marked_json_report_ignores_trailing_serial_login_banner(self):
        value = (
            '\n{"manager_init_ms":550,"target":"smoke.target","units":[]}\n\n'
            'Artix Linux 7.3.9-artix1-1 (ttyS0)\n\nrynit-lab login: '
        )
        self.assertEqual(
            extract_json_document(value),
            '{"manager_init_ms":550,"target":"smoke.target","units":[]}',
        )

    def test_marked_json_report_ignores_login_prompt_prefix(self):
        value = 'rynit-lab login: {"manager_init_ms":550,"target":"smoke.target"}'
        self.assertEqual(
            extract_json_document(value),
            '{"manager_init_ms":550,"target":"smoke.target"}',
        )

    def test_marked_json_report_rejects_invalid_or_non_object_payloads(self):
        for value in ('login prompt without a report', '[1,2]', ''):
            with self.subTest(value=value):
                with self.assertRaises(ValueError):
                    extract_json_document(value)

    def test_swapfile_reexec_requires_stable_file_and_post_handoff_swap_io(self):
        valid = (
            b"RYNIT_REEXEC_SWAPFILE_SUCCESS pid1_same=1 service_same=1 file_same=1 swap_active=1 target_active=1 restarts_same=1\n"
            b"RYNIT_SWAPFILE_PAGEOUT swapped_kib=16384 verified_bytes=16777216\n"
            b"RYNIT_REEXEC_SWAPFILE_PAGEOUT_SUCCESS verified=1\n"
        )
        self.assertTrue(parse_reexec_swapfile_state(valid))
        self.assertTrue(parse_reexec_swapfile_state(
            valid.replace(b"RYNIT_SWAPFILE_PAGEOUT ", b"rynit-lab login: RYNIT_SWAPFILE_PAGEOUT ")
        ))
        self.assertIsNone(parse_reexec_swapfile_state(valid.replace(b"file_same=1", b"file_same=0")))
        self.assertIsNone(parse_reexec_swapfile_state(valid.replace(b"swapped_kib=16384", b"swapped_kib=0")))
        self.assertIsNone(parse_reexec_swapfile_state(valid + valid.splitlines(keepends=True)[0]))

    def test_zram_reexec_requires_stable_identity_and_post_handoff_swap_io(self):
        valid = (
            b"RYNIT_REEXEC_ZRAM_SUCCESS pid1_same=1 service_same=1 device_same=1 swap_active=1 target_active=1 restarts_same=1\n"
            b"RYNIT_ZRAM_PAGEOUT swapped_kib=16384 verified_bytes=16777216\n"
            b"RYNIT_REEXEC_ZRAM_PAGEOUT_SUCCESS verified=1\n"
        )
        self.assertTrue(parse_reexec_zram_state(valid))
        self.assertTrue(parse_reexec_zram_state(
            valid.replace(b"RYNIT_ZRAM_PAGEOUT ", b"rynit-lab login: RYNIT_ZRAM_PAGEOUT ")
        ))
        self.assertIsNone(parse_reexec_zram_state(valid.replace(b"device_same=1", b"device_same=0")))
        self.assertIsNone(parse_reexec_zram_state(valid.replace(b"target_active=1", b"target_active=0")))
        self.assertIsNone(parse_reexec_zram_state(valid.replace(b"swapped_kib=16384", b"swapped_kib=0")))
        self.assertIsNone(parse_reexec_zram_state(valid.replace(b"verified=1", b"verified=0")))
        self.assertIsNone(parse_reexec_zram_state(valid + valid.splitlines(keepends=True)[0]))

    def test_desktop_reexec_marker_requires_pid1_and_all_session_processes(self):
        from lab import DESKTOP_REEXEC_SUCCESS

        marker = (
            b"RYNIT_DESKTOP_REEXEC_SUCCESS pid1_same=1 user_manager_same=1 dbus_same=1 "
            b"labwc_same=1 pipewire_same=1 wireplumber_same=1 system_services_same=1 "
            b"system_service_processes=5 dbus_system_same=1 elogind_same=1 udevd_same=1"
        )
        self.assertIsNotNone(DESKTOP_REEXEC_SUCCESS.search(marker))
        self.assertIsNotNone(DESKTOP_REEXEC_SUCCESS.search(marker + b"\r\nnext"))
        for field in (
            b"pid1_same", b"user_manager_same", b"dbus_same", b"labwc_same",
            b"pipewire_same", b"wireplumber_same", b"system_services_same",
            b"dbus_system_same", b"elogind_same", b"udevd_same",
        ):
            broken = marker.replace(field + b"=1", field + b"=0")
            self.assertIsNone(DESKTOP_REEXEC_SUCCESS.search(broken))
        self.assertIsNone(DESKTOP_REEXEC_SUCCESS.search(
            marker.replace(b"system_service_processes=5", b"system_service_processes=2")
        ))

    def test_serial_login_accepts_reexec_desktop_target_readiness(self):
        login = SerialLogin("disposable-token", desktop=True)
        line = (
            "rynit-lab login: RYNIT_READY target=reexec-desktop-lab.target "
            "init_ms=17 elapsed_ms=1443"
        )
        self.assertEqual(login.reply(line, 1, {}), "ryninteractive\r")

    def test_active_automount_marker_requires_both_mounts_data_and_expiry(self):
        marker = (
            "RYNIT_REEXEC_AUTOMOUNT_ACTIVE_SUCCESS pid1_same=1 automount_id_same=1 "
            "backing_id_same=1 data_same=1 expiry_restored=1 reactivated=1"
        )
        self.assertEqual(parse_reexec_active_automount_state(marker), (1, 1, 1, 1, 1, 1))
        for field in (
            "pid1_same", "automount_id_same", "backing_id_same", "data_same",
            "expiry_restored", "reactivated"
        ):
            self.assertIsNone(
                parse_reexec_active_automount_state(
                    marker.replace(f"{field}=1", f"{field}=0")
                )
            )

    def test_automount_refusal_marker_requires_every_worker_and_recovery_check(self):
        marker = (
            "RYNIT_REEXEC_AUTOMOUNT_REFUSAL_SUCCESS pid1_same=1 service_same=1 "
            "attach_refused=1 manager_responsive=1 mount_completed=1 stable_reexec=1 "
            "expiry_refused=1 expiry_completed=1 reactivated=1"
        )
        self.assertTrue(parse_reexec_automount_refusal_state(marker))
        for field in (
            "pid1_same", "service_same", "attach_refused", "manager_responsive",
            "mount_completed", "stable_reexec", "expiry_refused", "expiry_completed",
            "reactivated",
        ):
            self.assertFalse(
                parse_reexec_automount_refusal_state(
                    marker.replace(f"{field}=1", f"{field}=0")
                )
            )

    def test_reexec_mount_marker_requires_full_mount_lifecycle(self):
        marker = (
            "RYNIT_REEXEC_MOUNT_SUCCESS pid1_same=1 restored=1 identity_same=1 "
            "data_same=1 stopped=1"
        )
        self.assertEqual(parse_reexec_mount_state(marker), (1, 1, 1, 1, 1))
        for field in ("pid1_same", "restored", "identity_same", "data_same", "stopped"):
            self.assertIsNone(parse_reexec_mount_state(marker.replace(f"{field}=1", f"{field}=0")))

    def test_reexec_automount_marker_requires_identity_restore_and_activation(self):
        marker = (
            "RYNIT_REEXEC_AUTOMOUNT_SUCCESS pid1_same=1 restored=1 activated=1"
        )
        self.assertEqual(parse_reexec_automount_state(marker), (1, 1, 1))
        self.assertIsNone(
            parse_reexec_automount_state(marker.replace("restored=1", "restored=0"))
        )
        self.assertIsNone(
            parse_reexec_automount_state(marker.replace("activated=1", "activated=0"))
        )

    def test_reexec_socket_marker_requires_pid_identity_stream_queue_and_datagram_replies(self):
        marker = (
            "RYNIT_REEXEC_SOCKET_SUCCESS pid1_same=1 listener_reply=1 "
            "accepted_queue=1 datagram_reply=1"
        )
        self.assertEqual(parse_reexec_socket_state(marker), (1, 1, 1, 1))
        self.assertIsNone(
            parse_reexec_socket_state(marker.replace("listener_reply=1", "listener_reply=0"))
        )
        self.assertIsNone(
            parse_reexec_socket_state(marker.replace("accepted_queue=1", "accepted_queue=0"))
        )
        self.assertIsNone(
            parse_reexec_socket_state(marker.replace("datagram_reply=1", "datagram_reply=0"))
        )
        self.assertIsNone(
            parse_reexec_socket_state(marker.replace("pid1_same=1", "pid1_same=0"))
        )

    def test_reexec_path_marker_requires_identity_and_every_path_trigger(self):
        marker = (
            "RYNIT_REEXEC_PATH_SUCCESS pid1_same=1 exists=1 modified=1 "
            "glob=1 directory=1"
        )
        self.assertEqual(parse_reexec_path_state(marker), (1, 1, 1, 1, 1))
        self.assertIsNone(parse_reexec_path_state(marker.replace("glob=1", "glob=0")))
        self.assertIsNone(parse_reexec_path_state(marker.replace("pid1_same=1", "pid1_same=0")))

    def test_reexec_notify_marker_requires_stable_service_and_received_notification(self):
        marker = (
            "RYNIT_REEXEC_NOTIFY_SUCCESS notify_pid_before=62 notify_pid_after=62 "
            "notify_starttime_before=1300 notify_starttime_after=1300 "
            "notify_service_log_after_count=1 notify_event_after_count=1 "
            "notify_watchdog_expired=1"
        )
        self.assertEqual(parse_reexec_notify_identity(marker), (62, 1300))
        self.assertIsNone(
            parse_reexec_notify_identity(
                marker.replace("notify_pid_after=62", "notify_pid_after=63")
            )
        )
        self.assertIsNone(
            parse_reexec_notify_identity(
                marker.replace("notify_event_after_count=1", "notify_event_after_count=2")
            )
        )
        self.assertIsNone(
            parse_reexec_notify_identity(
                marker.replace("notify_watchdog_expired=1", "notify_watchdog_expired=0")
            )
        )

    def test_reexec_forking_marker_requires_stable_adopted_daemon(self):
        marker = (
            "RYNIT_REEXEC_FORKING_SUCCESS forking_pid_before=73 forking_pid_after=73 "
            "forking_starttime_before=1400 forking_starttime_after=1400"
        )
        self.assertEqual(parse_reexec_forking_identity(marker), (73, 1400))
        self.assertIsNone(
            parse_reexec_forking_identity(
                marker.replace("forking_pid_after=73", "forking_pid_after=74")
            )
        )
        self.assertIsNone(
            parse_reexec_forking_identity(
                marker.replace("forking_starttime_after=1400", "forking_starttime_after=1401")
            )
        )

    def test_reexec_timer_marker_requires_original_deadline_and_expiration(self):
        marker = (
            "RYNIT_REEXEC_TIMER_SUCCESS timer_remaining_before_ms=3800 "
            "timer_remaining_after_ms=3768 handoff_elapsed_ms=32 timer_fired=1"
        )
        self.assertEqual(parse_reexec_timer_state(marker), (3800, 3768, 32))
        self.assertIsNone(
            parse_reexec_timer_state(
                marker.replace("timer_remaining_after_ms=3768", "timer_remaining_after_ms=4000")
            )
        )
        self.assertIsNone(
            parse_reexec_timer_state(marker.replace("timer_fired=1", "timer_fired=0"))
        )

    def test_reexec_calendar_marker_requires_realtime_deadline_and_stamp_advance(self):
        marker = (
            "RYNIT_REEXEC_CALENDAR_SUCCESS before_ms=850 after_ms=770 elapsed_ms=80 "
            "stamp_before=1765740000123456789 stamp_after=1765740001250000000 fired=1"
        )
        self.assertEqual(
            parse_reexec_calendar_state(marker),
            (850, 770, 80, 1765740000123456789, 1765740001250000000, 1),
        )
        self.assertIsNone(
            parse_reexec_calendar_state(
                marker.replace("after_ms=770", "after_ms=950")
            )
        )
        self.assertIsNone(
            parse_reexec_calendar_state(
                marker.replace("stamp_after=1765740001250000000", "stamp_after=1765740000123456789")
            )
        )
        self.assertIsNone(
            parse_reexec_calendar_state(marker.replace("fired=1", "fired=0"))
        )

    def test_reexec_success_marker_requires_stable_pid1_and_service_identity(self):
        marker = (
            "RYNIT_REEXEC_SUCCESS pid1=1 starttime_before=8 starttime_after=8 "
            "service_pid_before=41 service_pid_after=41 "
            "service_starttime_before=999 service_starttime_after=999 service_log_after_count=1"
        )
        self.assertEqual(parse_reexec_identity(marker), (41, 999))
        self.assertIsNone(
            parse_reexec_identity(
                marker.replace("service_pid_after=41", "service_pid_after=42")
            )
        )
        self.assertIsNone(
            parse_reexec_identity(marker.replace("starttime_after=8", "starttime_after=9"))
        )
        self.assertIsNone(
            parse_reexec_identity(
                marker.replace("service_log_after_count=1", "service_log_after_count=2")
            )
        )

    def test_reexec_full_run_marker_requires_enospc_and_restored_capacity(self):
        serial = (
            "RYNIT_REEXEC_FULL_RUN_PRESSURE filled_bytes=16777216 "
            "configured_limit_bytes=19922944 enospc=1\n"
            "RYNIT_REEXEC_FULL_RUN_RECOVERED filled_bytes=16777216 "
            "configured_limit_bytes=19922944 original_size_bytes=2147483648 "
            "restored_size_bytes=2147483648\n"
        )
        self.assertEqual(
            parse_reexec_full_run_state(serial),
            (16777216, 19922944, 2147483648, 2147483648),
        )
        self.assertIsNone(parse_reexec_full_run_state(serial.replace("enospc=1", "enospc=0")))
        self.assertIsNone(
            parse_reexec_full_run_state(
                serial.replace("restored_size_bytes=2147483648", "restored_size_bytes=1048576")
            )
        )
        self.assertIsNone(
            parse_reexec_full_run_state(
                serial.replace("filled_bytes=16777216 configured_limit_bytes=19922944 original_size", "filled_bytes=16777215 configured_limit_bytes=19922944 original_size")
            )
        )

    def test_reexec_exec_failure_marker_requires_old_manager_and_service_recovery(self):
        marker = (
            "RYNIT_REEXEC_FAILURE_RECOVERED pid1_starttime_before=8 pid1_starttime_after=8 "
            "service_pid_before=41 service_pid_after=41 "
            "service_starttime_before=999 service_starttime_after=999 "
            "service_log_after_count=1 refusal=1"
        )
        self.assertEqual(parse_reexec_failure_recovered(marker), (41, 999))
        self.assertIsNone(
            parse_reexec_failure_recovered(
                marker.replace("service_pid_after=41", "service_pid_after=42")
            )
        )
        self.assertIsNone(
            parse_reexec_failure_recovered(
                marker.replace("service_log_after_count=1", "service_log_after_count=2")
            )
        )

    def test_reexec_restore_rollback_marker_requires_previous_image_and_service_recovery(self):
        marker = (
            "RYNIT_REEXEC_ROLLBACK_RECOVERED pid1_starttime_before=8 pid1_starttime_after=8 "
            "service_pid_before=41 service_pid_after=41 "
            "service_starttime_before=999 service_starttime_after=999 "
            "service_log_after_count=1 rollback=1"
        )
        self.assertEqual(parse_reexec_rollback_recovered(marker), (41, 999))
        self.assertIsNone(
            parse_reexec_rollback_recovered(
                marker.replace("pid1_starttime_after=8", "pid1_starttime_after=9")
            )
        )
        self.assertIsNone(
            parse_reexec_rollback_recovered(
                marker.replace("service_log_after_count=1", "service_log_after_count=2")
            )
        )

    def test_reexec_handoff_fault_marker_requires_exact_fault_and_rollback_state(self):
        from lab import parse_reexec_handoff_fault_rejected, parse_reexec_rollback_state

        for fault in ("manifest", "version"):
            marker = f"RYNIT_REEXEC_HANDOFF_FAULT_REJECTED fault={fault} refusal=1"
            self.assertTrue(parse_reexec_handoff_fault_rejected(marker, fault))
            self.assertIsNone(parse_reexec_handoff_fault_rejected(marker, "other"))
            self.assertIsNone(parse_reexec_handoff_fault_rejected(marker + "\n" + marker, fault))

        rollback = (
            "RYNIT_REEXEC_ROLLBACK_STATE service_active=1 main_pid_same=1 restarts_zero=1 "
            "target_active=1 start_hooks_once=1 manager_responsive=1"
        )
        self.assertTrue(parse_reexec_rollback_state(rollback))
        self.assertIsNone(parse_reexec_rollback_state(rollback + "\n" + rollback))
        for field in (
            "service_active", "main_pid_same", "restarts_zero", "target_active",
            "start_hooks_once", "manager_responsive",
        ):
            self.assertIsNone(parse_reexec_rollback_state(rollback.replace(f"{field}=1", f"{field}=0")))

    def test_reexec_child_exit_marker_requires_clean_old_manager_recovery(self):
        marker = (
            "RYNIT_REEXEC_CHILD_EXIT_RECOVERED pid1_same=1 unit_failed=1 "
            "main_pid_zero=1 target_failed=1 target_active=0 process_gone=1 service_group_empty=1 "
            "restarts_zero=1 log_before_count=1 log_after_count=0 "
            "manager_responsive=1 refusal=1"
        )
        self.assertTrue(parse_reexec_child_exit_recovered(marker))
        for required_state in (
            "pid1_same=1", "unit_failed=1", "main_pid_zero=1", "target_failed=1", "target_active=0",
            "process_gone=1", "service_group_empty=1", "restarts_zero=1",
            "log_before_count=1", "log_after_count=0", "manager_responsive=1", "refusal=1",
        ):
            replacement = required_state[:-1] + (
                "0" if required_state.endswith("1") else "1"
            )
            self.assertIsNone(
                parse_reexec_child_exit_recovered(
                    marker.replace(required_state, replacement)
                )
            )
        self.assertIsNone(parse_reexec_child_exit_recovered(""))

    def test_reexec_multi_marker_requires_stable_second_service_and_single_log(self):
        marker = (
            "RYNIT_REEXEC_MULTI_SUCCESS simple_pid_before=52 simple_pid_after=52 "
            "simple_starttime_before=1200 simple_starttime_after=1200 "
            "simple_log_after_count=1"
        )
        self.assertEqual(parse_reexec_multi_identity(marker), (52, 1200))
        self.assertIsNone(
            parse_reexec_multi_identity(
                marker.replace("simple_pid_after=52", "simple_pid_after=53")
            )
        )
        self.assertIsNone(
            parse_reexec_multi_identity(
                marker.replace("simple_log_after_count=1", "simple_log_after_count=2")
            )
        )

    def test_scratch_state_reuses_boot_files_for_persistent_source_image(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            state = root / "scratch"
            image = source / "base.qcow2"
            image.parent.mkdir()
            image.touch()
            source_boot = source / "installed" / image.name
            source_boot.mkdir(parents=True)
            kernel = source_boot / "vmlinuz"
            initramfs = source_boot / "initramfs"
            kernel.touch()
            initramfs.touch()

            with patch("lab.SOURCE_STATE", source), patch("lab.STATE", state), patch(
                "lab.extract_kernel"
            ) as extract:
                self.assertEqual(ensure_boot_files(image), (kernel, initramfs))
                extract.assert_not_called()

    def test_scratch_state_does_not_reuse_boot_files_by_external_basename(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            state = root / "scratch"
            source_boot = source / "installed" / "base.qcow2"
            source_boot.mkdir(parents=True)
            (source_boot / "vmlinuz").touch()
            (source_boot / "initramfs").touch()
            external = root / "external" / "base.qcow2"
            external.parent.mkdir()
            external.touch()

            def extract(image):
                self.assertEqual(Path(image), external)
                destination = state / "installed" / external.name
                destination.mkdir(parents=True)
                (destination / "vmlinuz").touch()
                (destination / "initramfs").touch()

            with patch("lab.SOURCE_STATE", source), patch("lab.STATE", state), patch(
                "lab.extract_kernel", side_effect=extract
            ) as extract_mock:
                self.assertEqual(
                    ensure_boot_files(external),
                    (
                        state / "installed" / external.name / "vmlinuz",
                        state / "installed" / external.name / "initramfs",
                    ),
                )
                extract_mock.assert_called_once_with(external)

    def test_vm_state_guard_accepts_symlinked_state_and_rejects_siblings(self):
        with TemporaryDirectory(dir=STATE) as temporary:
            root = Path(temporary)
            state = root / "real-state"
            state.mkdir()
            alias = root / "state"
            alias.symlink_to(state, target_is_directory=True)
            with patch("lab.STATE", alias), patch("lab.SOURCE_STATE", alias):
                self.assertTrue(is_state_child(alias / "candidate.qcow2"))
                self.assertTrue(is_state_child(state / "candidate.qcow2"))
                self.assertFalse(is_state_child(root / "candidate.qcow2"))

    def test_manager_marker_can_follow_an_unterminated_getty_prompt(self):
        line = (
            "rynit-lab login: RYNIT_READY target=interactive-lab.target "
            "init_ms=17 elapsed_ms=1443 scheduler=static estimates=0"
        )
        record = READY.match(line)
        self.assertEqual(record.groups(), ("rynit-lab login:", "interactive-lab.target", "17", "1443"))
        login = SerialLogin("disposable-token")
        self.assertEqual(login.reply(line, 1, {}), "ryninteractive\r")

    def test_dinit_interactive_login_waits_for_recovery_marker_and_accepts_same_line_prompt(self):
        login = SerialLogin("disposable-token", desktop=True, supervisor="dinit")
        times = {}
        self.assertIsNone(login.reply("rynit-lab login:", 1, times))
        self.assertEqual(login.reply("DINIT_RECOVERY_READY", 2, times), "ryninteractive\r")
        self.assertEqual(times, {"dinit_ready_ms": 2})

        same_line = SerialLogin("disposable-token", desktop=True, supervisor="dinit")
        same_line_times = {}
        self.assertEqual(
            same_line.reply("rynit-lab login: DINIT_RECOVERY_READY", 3, same_line_times),
            "ryninteractive\r",
        )
        self.assertEqual(same_line_times, {"dinit_ready_ms": 3})

    def test_openrc_interactive_login_waits_for_readiness_marker_on_login_line(self):
        login = SerialLogin("disposable-token", desktop=True, supervisor="openrc")
        times = {}
        self.assertIsNone(login.reply("rynit-lab login:", 1, times))
        self.assertEqual(
            login.reply("rynit-lab login: RYNIT_OPENRC_DESKTOP_SYSTEM_READY", 2, times),
            "ryninteractive\r",
        )
        self.assertEqual(times, {"openrc_ready_ms": 2})

        same_line = SerialLogin("disposable-token", desktop=True, supervisor="openrc")
        same_line_times = {}
        self.assertEqual(
            same_line.reply("rynit-lab login: RYNIT_OPENRC_DESKTOP_SYSTEM_READY", 3, same_line_times),
            "ryninteractive\r",
        )
        self.assertEqual(same_line_times, {"openrc_ready_ms": 3})

    def test_s6_interactive_login_accepts_readiness_marker_on_login_prompt_line(self):
        login = SerialLogin("disposable-token", desktop=True, supervisor="s6")
        times = {}
        self.assertEqual(
            login.reply("rynit-lab login: RYNIT_S6_DESKTOP_SYSTEM_READY", 7, times),
            "ryninteractive\r",
        )
        self.assertEqual(times, {"s6_ready_ms": 7})

    def test_runit_interactive_login_accepts_readiness_marker_on_login_prompt_line(self):
        login = SerialLogin("disposable-token", desktop=True, supervisor="runit")
        times = {}
        self.assertEqual(
            login.reply("rynit-lab login: RYNIT_RUNIT_DESKTOP_SYSTEM_READY", 9, times),
            "ryninteractive\r",
        )
        self.assertEqual(times, {"runit_ready_ms": 9})

    def test_systemd_interactive_login_waits_for_marker_and_accepts_same_line_prompt(self):
        login = SerialLogin("disposable-token", desktop=True, supervisor="systemd")
        times = {}
        self.assertIsNone(login.reply("rynit-lab login:", 1, times))
        self.assertEqual(
            login.reply("rynit-lab login: RYNIT_SYSTEMD_DESKTOP_SYSTEM_READY", 4, times),
            "ryninteractive\r",
        )
        self.assertEqual(times, {"systemd_ready_ms": 4})

        separate = SerialLogin("disposable-token", desktop=True, supervisor="systemd")
        separate_times = {}
        self.assertIsNone(separate.reply("RYNIT_SYSTEMD_DESKTOP_SYSTEM_READY", 5, separate_times))
        self.assertEqual(separate.reply("rynit-lab login:", 6, separate_times), "ryninteractive\r")
        self.assertEqual(separate_times, {"systemd_ready_ms": 5})

    def test_osc_terminal_metadata_does_not_hide_systemd_login_markers(self):
        raw = (
            b"\x1b]3008;start=0123;user=ryninteractive\x1b\\"
            b"RYNIT_INTERACTIVE_AUTHENTICATED uid=1000 session=1\r\n"
        )
        self.assertEqual(
            clean_terminal(raw), b"RYNIT_INTERACTIVE_AUTHENTICATED uid=1000 session=1\r\n"
        )

    def test_systemd_desktop_fixture_uses_the_current_arch_package_set(self):
        expected_packages = (
            (STATE / "packages", "rynit-0.1.0-68-*.pkg.tar.zst"),
            (STATE / "packages", "rynit-tools-0.1.0-68-*.pkg.tar.zst"),
            (STATE / "packages", "rynit-services-0.1.0-68-*.pkg.tar.zst"),
            (STATE / "packages" / "r68-desktop-artix-only", "rynit-artix-0.1.0-21-*.pkg.tar.zst"),
        )
        if any(len(tuple(directory.glob(pattern))) != 1 for directory, pattern in expected_packages):
            self.skipTest("requires the locally built Artix desktop package fixture")
        packages = systemd_desktop_package_set()
        self.assertEqual(
            {package.name for package in packages},
            {
                "rynit-0.1.0-68-x86_64.pkg.tar.zst",
                "rynit-tools-0.1.0-68-x86_64.pkg.tar.zst",
                "rynit-services-0.1.0-68-x86_64.pkg.tar.zst",
                "rynit-artix-0.1.0-21-x86_64.pkg.tar.zst",
            },
        )

    def test_display_manager_markers_can_follow_an_unterminated_getty_prompt(self):
        greeter = display_manager_readiness(
            "rynit-lab login: RYNIT_DISPLAY_MANAGER_GREETER_READY "
            "sddm_pid=303 greeter_pid=394 xorg_pid=324",
            greeter_only=True,
        )
        self.assertEqual(greeter.groups(), ("303", "394", "324"))
        session = display_manager_readiness(
            "RYNIT_DISPLAY_MANAGER_READY sddm_pid=303 greeter_pid=394 xorg_pid=324 "
            "user_manager_pid=379 session=2 pss_kib=1008"
        )
        self.assertEqual(session.groups(), ("303", "394", "324", "379", "2", "1008"))

    def test_display_manager_reexec_marker_requires_preserved_process_groups(self):
        marker = (
            "RYNIT_DISPLAY_MANAGER_REEXEC_SUCCESS pid1_same=1 sddm_same=1 "
            "xorg_same=1 user_manager_same=1 session_bus_same=1 labwc_same=1 "
            "pipewire_same=1 wireplumber_same=1 system_services_same=1 "
            "system_service_processes=6"
        )
        record = display_manager_reexec_readiness("rynit-lab login: " + marker)
        self.assertEqual(record.group(1), "6")
        self.assertIsNone(
            display_manager_reexec_readiness(marker.replace("xorg_same=1", "xorg_same=0"))
        )
        self.assertIsNotNone(FATAL.search("RYNIT_DISPLAY_MANAGER_FAILED process-identity"))

    def test_interactive_login_waits_for_readiness_and_uses_exact_response(self):
        login = SerialLogin("disposable-token")
        times = {}
        self.assertIsNone(login.reply("rynit-lab login:", 1, times))
        self.assertEqual(login.reply("RYNIT_READY target=interactive-lab.target init_ms=3 elapsed_ms=4", 2, times),
                         "ryninteractive\r")
        self.assertEqual(login.reply("Password:", 3, times), "wrong-disposable-token\r")
        self.assertIsNone(login.reply("Password:", 4, times))
        self.assertIsNone(login.reply("Login incorrect", 5, times))
        self.assertEqual(login.reply("rynit-lab login:", 6, times), "ryninteractive\r")
        self.assertEqual(login.reply("Password:", 7, times), "disposable-token\r")
        command = login.reply("RYNIT_INTERACTIVE_AUTHENTICATED uid=1001 session=2", 8, times)
        self.assertIsNone(login.reply(command.strip(), 9, times))
        self.assertEqual(login.reply("RYNIT_INTERACTIVE_COMMAND_COMPLETE", 10, times), "exit\r")
        self.assertIsNone(login.reply("rynit-lab login:", 11, times))
        self.assertEqual(times, {"interactive_denied_ms": 5, "interactive_authenticated_ms": 8,
                                 "interactive_command_ms": 10, "interactive_logout_ms": 11})

    def test_desktop_teardown_requires_a_prior_readiness_marker(self):
        login = SerialLogin("disposable-token", desktop=True)
        login.phase = "await-shell"
        times = {}
        self.assertEqual(login.reply("RYNIT_INTERACTIVE_AUTHENTICATED uid=1001 session=2", 1, times),
                         "/usr/bin/dbus-run-session -- /usr/lib/rynit/guest-desktop-session\r")
        self.assertIsNone(login.reply("RYNIT_DESKTOP_TEST_COMPLETE", 2, times))
        self.assertNotIn("desktop_shutdown_ms", times)
        self.assertIsNone(login.reply("RYNIT_DESKTOP_READY", 3, times))
        self.assertEqual(login.reply("RYNIT_DESKTOP_TEST_COMPLETE", 4, times),
                         "printf '%s%s\\n' RYNIT_INTERACTIVE_COMMAND_ COMPLETE\r")
        self.assertEqual(times, {"interactive_authenticated_ms": 1, "desktop_ready_ms": 3, "desktop_shutdown_ms": 4})


class GamemodeTestWiring(unittest.TestCase):
    def test_real_gamemode_run_uses_the_disposable_guest_service_harness(self):
        options = SimpleNamespace(
            launch_mode=None, kind="gamemode", image=Path("/unused/artix.qcow2")
        )
        with patch("lab.test_provisioned_service") as execute:
            lab_test(options)
        execute.assert_called_once_with(
            options, options.image, name="gamemode", target="gamemode-lab.target",
            fixtures=("guest-gamemode-session.sh", "guest-gamemode-held-probe.sh")
        )

    def test_real_gamemode_package_install_has_a_network_safe_timeout(self):
        self.assertEqual(provisioned_service_timeout("gamemode", 45), 300)
        self.assertEqual(provisioned_service_timeout("gamemode", 400), 400)


class FishCompletionTestWiring(unittest.TestCase):
    def test_fish_completion_test_uses_the_disposable_guest_harness(self):
        options = SimpleNamespace(
            launch_mode=None, kind="fish-completions", image=Path("/games2/artix.qcow2")
        )
        with patch("lab.test_provisioned_service") as execute:
            lab_test(options)
        execute.assert_called_once_with(
            options, options.image, name="fish-completions",
            target="fish-completions-lab.target"
        )

    def test_fish_package_install_has_a_network_safe_timeout(self):
        self.assertEqual(provisioned_service_timeout("fish-completions", 45), 300)
        self.assertEqual(provisioned_service_timeout("fish-completions", 400), 400)


class LuksTestWiring(unittest.TestCase):
    def test_cryptsetup_bootstrap_has_time_for_artix_package_downloads(self):
        self.assertEqual(provisioned_service_timeout("luks", 600), 1800)
        self.assertEqual(provisioned_service_timeout("luks", 2400), 2400)


class InteractiveTestWiring(unittest.TestCase):
    def test_desktop_reexec_fixture_activates_artix_desktop_services(self):
        target = (Path(__file__).parent / "services/reexec-desktop-lab.target").read_text()
        self.assertIn(
            "networkmanager.service seatd.service polkit.service",
            next(line for line in target.splitlines() if line.startswith("Requires=")),
        )
        installer = (Path(__file__).parent / "guest-install-desktop.sh").read_text()
        package_list = next(line for line in installer.splitlines() if line.startswith("          networkmanager"))
        self.assertIn("networkmanager seatd", package_list)
        self.assertIn('pacman -Syu --needed --noconfirm "${packages[@]}"', installer)

    def test_dinit_supervisor_is_wired_to_desktop_readiness_test(self):
        options = SimpleNamespace(
            launch_mode=None, kind="desktop", image=Path("/games2/desktop.qcow2"),
            memory=4096, cpus=4, timeout=90, verbose=False, supervisor="dinit"
        )
        with patch("lab.run_interactive", return_value={"error": None}) as execute:
            lab_test(options)
        self.assertEqual(execute.call_args.args[:4], (options.image, 4096, 4, 90))
        self.assertEqual(execute.call_args.args[4].name, "desktop-desktop-dinit-test.serial")
        self.assertTrue(execute.call_args.kwargs["desktop"])

    def test_dinit_migration_stages_the_environment_and_identity_fixture(self):
        options = SimpleNamespace(
            kind="dinit-migrate", image=Path("/games2/migration.qcow2"),
            memory=4096, cpus=4, timeout=90, verbose=False, launch_mode=None
        )
        with patch("lab.test_provisioned_service") as execute:
            lab_test(options)
        self.assertEqual(execute.call_args.kwargs["name"], "dinit-migrate")
        self.assertIn(
            "fixtures/dinit-migrate-environment",
            execute.call_args.kwargs["fixtures"],
        )
        fixture = (Path(__file__).parent / "fixtures/dinit-migrate-environment").read_text()
        setup = (Path(__file__).parent / "guest-dinit-migrate-setup.sh").read_text()
        self.assertIn("env-file=../../etc/rynit-dinit-env/daemon.env", fixture)
        self.assertIn("working-dir=../../etc/rynit-dinit-env", fixture)
        self.assertIn("environment_dir=/etc/rynit-dinit-env", setup)

    def test_s6_supervisor_is_wired_to_desktop_readiness_test(self):
        options = SimpleNamespace(
            launch_mode=None, kind="desktop", image=Path("/games2/desktop.qcow2"),
            memory=4096, cpus=4, timeout=120, verbose=False, supervisor="s6"
        )
        with patch("lab.run_interactive", return_value={"error": None}) as execute:
            lab_test(options)
        self.assertEqual(execute.call_args.args[:4], (options.image, 4096, 4, 120))
        self.assertEqual(execute.call_args.args[4].name, "desktop-desktop-s6-test.serial")
        self.assertTrue(execute.call_args.kwargs["desktop"])
        self.assertEqual(execute.call_args.kwargs["supervisor"], "s6")

    def test_runit_supervisor_is_wired_to_desktop_readiness_test(self):
        options = SimpleNamespace(
            launch_mode=None, kind="desktop", image=Path("/games2/desktop.qcow2"),
            memory=4096, cpus=4, timeout=120, verbose=False, supervisor="runit"
        )
        with patch("lab.run_interactive", return_value={"error": None}) as execute:
            lab_test(options)
        self.assertEqual(execute.call_args.args[:4], (options.image, 4096, 4, 120))
        self.assertEqual(execute.call_args.args[4].name, "desktop-desktop-runit-test.serial")
        self.assertTrue(execute.call_args.kwargs["desktop"])
        self.assertEqual(execute.call_args.kwargs["supervisor"], "runit")

    def test_systemd_supervisor_is_wired_to_arch_desktop_readiness_test(self):
        options = SimpleNamespace(
            launch_mode=None, kind="desktop", image=Path("/games2/arch-desktop.qcow2"),
            memory=4096, cpus=4, timeout=120, verbose=False, supervisor="systemd"
        )
        with patch("lab.run_interactive", return_value={"error": None}) as execute:
            lab_test(options)
        self.assertEqual(execute.call_args.args[:4], (options.image, 4096, 4, 120))
        self.assertEqual(execute.call_args.args[4].name, "arch-desktop-desktop-systemd-test.serial")
        self.assertTrue(execute.call_args.kwargs["desktop"])
        self.assertEqual(execute.call_args.kwargs["supervisor"], "systemd")

    def test_dinit_supervisor_is_rejected_for_other_test_kinds(self):
        options = SimpleNamespace(kind="interactive", supervisor="dinit")
        with self.assertRaisesRegex(RuntimeError, "supported only for desktop"):
            lab_test(options)


class Clone3TestWiring(unittest.TestCase):
    def test_clone3_suite_uses_a_fresh_pid1_build_and_selected_vm_image(self):
        options = SimpleNamespace(
            launch_mode=None, kind="clone3", image=Path("/games2/artix.qcow2")
        )
        with patch("lab.test_clone3") as execute:
            lab_test(options)
        execute.assert_called_once_with(options, options.image)

    def test_clone3_suite_rejects_a_launch_mode_override(self):
        options = SimpleNamespace(
            launch_mode="async", kind="clone3", image=Path("/games2/artix.qcow2")
        )
        with self.assertRaisesRegex(RuntimeError, "does not accept a launch mode"):
            lab_test(options)


class Clone3BenchmarkParserTests(unittest.TestCase):
    def test_parse_alternating_clone3_and_fork_pidfd_open_pairs(self):
        console = "\n".join((
            "rynit-lab login: RYNIT_CLONE3_BENCH_BEGIN pairs=4 iterations=100",
            "rynit-lab login: RYNIT_CLONE3_BENCH_SAMPLE pair=1 first=clone3 clone3_ns=5000 fork_pidfd_open_ns=7000",
            "RYNIT_CLONE3_BENCH_SAMPLE pair=2 first=fork_pidfd_open clone3_ns=6000 fork_pidfd_open_ns=8000",
            "RYNIT_CLONE3_BENCH_SAMPLE pair=3 first=clone3 clone3_ns=5500 fork_pidfd_open_ns=7500",
            "RYNIT_CLONE3_BENCH_SAMPLE pair=4 first=fork_pidfd_open clone3_ns=6500 fork_pidfd_open_ns=8500",
            "RYNIT_CLONE3_BENCH_END",
        ))
        result = parse_clone3_benchmark(console)
        self.assertEqual(result["pairs"], 4)
        self.assertEqual(result["iterations_per_mode"], 100)
        self.assertEqual(result["clone3_ns_per_spawn"]["median"], 5750.0)
        paired = result["paired_clone3_minus_fork_pidfd_open_ns"]
        self.assertEqual(paired["median"], -2000.0)
        self.assertEqual((paired["first_lower"], paired["equal"], paired["first_higher"]), (4, 0, 0))
        self.assertIsNone(paired["median_rank_interval_95"])

    def test_reject_incomplete_duplicate_or_unpaired_samples(self):
        header = "RYNIT_CLONE3_BENCH_BEGIN pairs=2 iterations=10\n"
        first = "RYNIT_CLONE3_BENCH_SAMPLE pair=1 first=clone3 clone3_ns=5 fork_pidfd_open_ns=7\n"
        second = "RYNIT_CLONE3_BENCH_SAMPLE pair=2 first=fork_pidfd_open clone3_ns=6 fork_pidfd_open_ns=8\n"
        footer = "RYNIT_CLONE3_BENCH_END"
        for body in (first + footer, first + first + footer, first + second.replace("fork_pidfd_open", "clone3", 1) + footer):
            with self.subTest(body=body), self.assertRaises(ValueError):
                parse_clone3_benchmark(header + body)


class RootPartitionTests(unittest.TestCase):
    def test_guest_source_archive_keeps_test_fixtures_without_bulk_fuzz_corpus(self):
        with TemporaryDirectory() as temporary:
            archive = Path(temporary) / "source.tar"
            create_guest_source_archive(archive)
            with tarfile.open(archive) as source:
                names = set(source.getnames())
        self.assertTrue("fuzz/fuzz_targets/reexec_handoff.rs" in names)
        for fixture in (
            "minimal-v5-path-watch",
            "minimal-v5-path-route",
            "minimal-v6-socket-queue",
            "minimal-v7-automount",
        ):
            self.assertIn(f"fuzz/corpus/reexec_handoff/{fixture}", names)
        self.assertNotIn("fuzz/corpus/reexec_handoff/12fc14877a5e5d65179b0e44e04d45acd92935b2", names)
        self.assertTrue("tests/shell-completions.sh" in names)
        self.assertIn("packaging/artix/PKGBUILD", names)
        self.assertIn("packaging/artix/compat/PKGBUILD", names)
        self.assertIn("packaging/artix/migrate/PKGBUILD", names)
        self.assertFalse(any(
            name.rstrip("/") == excluded or name.startswith(excluded + "/")
            for name in names
            for excluded in ("packaging/artifacts", "packaging/artix/artifacts")
        ))


    def test_debug_manager_profile_changes_only_the_core_package_build(self):
        pkgbuild = (Path(__file__).parent.parent / "packaging/artix/PKGBUILD").read_text()
        audited = enable_debug_assertions_for_manager(pkgbuild)
        self.assertIn("CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true cargo build --release", audited)
        self.assertEqual(audited.count("CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true"), 1)
        self.assertIn("cargo test --locked", audited)
        self.assertIn('cargo_features+=(--features vm-reexec-test)', audited)

    def test_debug_manager_profile_rejects_unknown_build_layout(self):
        with self.assertRaisesRegex(RuntimeError, "could not identify"):
            enable_debug_assertions_for_manager("cargo build --release")

    def test_artix_package_rebuild_stages_package_sources_without_binary_build(self):
        with TemporaryDirectory(dir=STATE) as temporary:
            root = Path(temporary)
            target = root / "target"
            (target / "examples").mkdir(parents=True)
            for fixture in ("lab-fixture", "schedule-work", "pam-session"):
                (target / "examples" / fixture).write_bytes(b"fixture")
            stage = root / "stage"
            stage.mkdir()
            options = SimpleNamespace(
                refresh_fixtures=False,
                install_packages=None,
                install_optional_packages=None,
                rebuild_artix_package=True,
                build_in_guest=False,
                with_extras=None,
                debug_manager_audit=False,
                desktop_guest=False,
                compare_guest=False,
                vm_reexec_test=False,
            )

            stage_deploy(stage, options, target)

            self.assertTrue((stage / "artix-package-only").is_file())
            self.assertTrue((stage / "artix-source/PKGBUILD").is_file())
            self.assertTrue((stage / "artix-source/packaging/artix/artix/PKGBUILD").is_file())
            self.assertTrue((stage / "artix-source/services/artix/sddm.service").is_file())
            self.assertTrue((stage / "artix-source/services/user").is_dir())
            self.assertTrue((stage / "guest-artix-package-rebuild.sh").is_file())
            self.assertTrue((stage / "bin/lab-fixture").is_file())
            self.assertFalse((stage / "bin/rynctl").exists())
            self.assertFalse((stage / "source.tar").exists())
            self.assertFalse((stage / "build-in-guest").exists())

    def test_vm_reexec_client_feature_is_staged_only_when_requested(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            target = root / "target"
            (target / "examples").mkdir(parents=True)
            for fixture in ("lab-fixture", "schedule-work", "pam-session"):
                (target / "examples" / fixture).write_bytes(b"fixture")
            stage = root / "stage"
            stage.mkdir()
            options = SimpleNamespace(
                refresh_fixtures=False,
                install_packages=None,
                install_optional_packages=None,
                build_in_guest=True,
                with_extras=None,
                debug_manager_audit=False,
                desktop_guest=False,
                compare_guest=False,
                vm_reexec_test=True,
            )
            with patch("lab.create_guest_source_archive"):
                stage_deploy(stage, options, target)
            self.assertTrue((stage / "with-vm-reexec-test").is_file())
            self.assertTrue((stage / "guest-reexec-calendar.sh").is_file())
            self.assertTrue((stage / "guest-reexec-path-setup.sh").is_file())
            self.assertTrue((stage / "guest-reexec-path.sh").is_file())
            self.assertTrue((stage / "guest-reexec-socket.sh").is_file())
            self.assertTrue((stage / "guest-reexec-automount.sh").is_file())
            self.assertTrue((stage / "guest-reexec-mount.sh").is_file())
            self.assertTrue((stage / "guest-reexec-active-automount.sh").is_file())
            self.assertTrue((stage / "guest-reexec-automount-refusal.sh").is_file())
            self.assertTrue((stage / "lab/reexec-calendar.target").is_file())
            self.assertTrue((stage / "lab/reexec-path.target").is_file())
            self.assertTrue((stage / "lab/reexec-socket.target").is_file())
            self.assertTrue((stage / "lab/reexec-automount.target").is_file())
            self.assertTrue((stage / "lab/reexec-mount.target").is_file())
            self.assertTrue((stage / "lab/reexec-data.mount").is_file())
            self.assertTrue((stage / "lab/reexec-active-automount.target").is_file())
            self.assertTrue((stage / "lab/reexec-active-data.mount").is_file())
            self.assertTrue((stage / "lab/reexec-active-data.automount").is_file())
            self.assertTrue((stage / "lab/reexec-automount-refusal.target").is_file())
            self.assertTrue((stage / "lab/reexec-refusal-data.mount").is_file())
            self.assertTrue((stage / "lab/reexec-refusal-data.automount").is_file())
            self.assertTrue((stage / "lab/reexec-automount-refusal-client.service").is_file())
            self.assertIn(
                "cargo_features+=(--features vm-reexec-test)",
                (Path(__file__).parent.parent / "packaging/artix/PKGBUILD").read_text(),
            )

    def test_selected_manager_tests_are_staged_for_a_fast_artix_guest_run(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            target = root / "target"
            (target / "examples").mkdir(parents=True)
            stage = root / "stage"
            stage.mkdir()
            tests = [
                "dependency_listing_includes_its_marker_within_the_byte_limit",
                "restart_budget_resets_after_a_stable_run",
            ]
            options = SimpleNamespace(
                refresh_fixtures=False,
                install_packages=None,
                install_optional_packages=None,
                build_in_guest=True,
                with_extras=None,
                debug_manager_audit=False,
                desktop_guest=False,
                compare_guest=False,
                vm_reexec_test=False,
                manager_tests=tests,
            )
            with patch("lab.create_guest_source_archive"):
                stage_deploy(stage, options, target)
            self.assertEqual((stage / "manager-tests").read_text(), "\n".join(tests) + "\n")
            build_script = (Path(__file__).parent / "guest-build.sh").read_text()
            self.assertIn('if [[ -f "$seed/manager-tests" ]]', build_script)
            self.assertIn("CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=/usr/bin/cc", build_script)
            self.assertIn("-C link-arg=-fuse-ld=bfd", build_script)

    def test_manager_test_filter_is_a_known_integration_test(self):
        self.assertEqual(
            MANAGER_TEST_FILTERS,
            (
                "exec_reload_reports_failure_and_enforces_the_service_deadline",
                "dependency_listing_includes_its_marker_within_the_byte_limit",
                "restart_budget_resets_after_a_stable_run",
            ),
        )

    def test_fixture_refresh_stages_reexec_test_system_units_when_requested(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            target = root / "target"
            (target / "examples").mkdir(parents=True)
            for fixture in ("lab-fixture", "schedule-work", "pam-session"):
                (target / "examples" / fixture).write_bytes(b"fixture")
            (target / "rynit").write_bytes(b"reexec-test-binary")
            stage = root / "stage"
            stage.mkdir()
            options = SimpleNamespace(
                refresh_fixtures=True,
                install_packages=None,
                install_optional_packages=None,
                build_in_guest=False,
                with_extras=None,
                debug_manager_audit=False,
                desktop_guest=False,
                compare_guest=False,
                vm_reexec_test=True,
            )
            stage_deploy(stage, options, target)
            self.assertTrue((stage / "fixtures-only").is_file())
            self.assertTrue((stage / "reexec-test-binary").is_file())
            self.assertEqual((stage / "bin/rynit").read_bytes(), b"reexec-test-binary")
            self.assertTrue((stage / "fixture-reexec-system-units").is_file())
            deploy_script = (Path(__file__).parent / "guest-deploy.sh").read_text()
            self.assertIn("if [[ -f \"$seed/fixture-reexec-system-units\" ]]; then", deploy_script)
            self.assertIn("reexec-live.service reexec-multi.target", deploy_script)

    def test_vm_reexec_client_feature_is_not_in_normal_build_seed(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            target = root / "target"
            (target / "examples").mkdir(parents=True)
            for fixture in ("lab-fixture", "schedule-work", "pam-session"):
                (target / "examples" / fixture).write_bytes(b"fixture")
            stage = root / "stage"
            stage.mkdir()
            options = SimpleNamespace(
                refresh_fixtures=False,
                install_packages=None,
                install_optional_packages=None,
                build_in_guest=True,
                with_extras=None,
                debug_manager_audit=False,
                desktop_guest=False,
                compare_guest=False,
                vm_reexec_test=False,
            )
            with patch("lab.create_guest_source_archive"):
                stage_deploy(stage, options, target)
            self.assertFalse((stage / "with-vm-reexec-test").exists())
            self.assertFalse((stage / "lab/reexec-calendar.target").exists())
            self.assertFalse((stage / "lab/reexec-live-calendar.timer").exists())

    def test_export_and_pid1_failures_are_fatal(self):
        self.assertIsNotNone(FATAL.search("RYNIT_EXPORT_FAILED"))
        self.assertIsNotNone(FATAL.search("rynit-lab login: RYNIT_FAILED target=default.target"))

    def test_partition_starts_after_the_artix_disk_header(self):
        with TemporaryDirectory() as temporary:
            disk = Path(temporary) / "disk.raw"
            partition = Path(temporary) / "partition.raw"
            data = bytes(range(256)) * 32
            with disk.open("wb") as writer:
                writer.write(b"partition table")
                writer.seek(1024 * 1024)
                writer.write(data)
            copy_root_partition(disk, partition)
            self.assertEqual(partition.read_bytes(), data)

    def test_sparse_copy_preserves_content_size_and_holes(self):
        with TemporaryDirectory() as temporary:
            source = Path(temporary) / "source.qcow2"
            destination = Path(temporary) / "copy.qcow2"
            with source.open("wb") as stream:
                stream.write(b"header")
                stream.seek(16 * 1024 * 1024)
                stream.write(b"tail")
            copy_sparse(source, destination)
            self.assertEqual(source.stat().st_size, destination.stat().st_size)
            self.assertEqual(source.read_bytes(), destination.read_bytes())
            self.assertLess(destination.stat().st_blocks * 512, 1024 * 1024)

    def test_default_scratch_uses_games2_when_available(self):
        selected = scratch_storage(minimum_free=1)
        self.assertTrue(selected.is_dir())

    def test_transient_scratch_accepts_another_games2_directory(self):
        with TemporaryDirectory(dir=STATE) as temporary:
            candidate = Path(temporary)
            with patch.dict("lab.os.environ", {"RYNIT_LAB_SCRATCH": str(candidate)}):
                with patch("lab.shutil.disk_usage", return_value=SimpleNamespace(free=2)):
                    self.assertEqual(scratch_storage(minimum_free=1), candidate.resolve())

    def test_transient_scratch_rejects_an_ssd_path_even_when_it_has_space(self):
        candidate = outside_games2_dir()
        with patch.dict("lab.os.environ", {"RYNIT_LAB_SCRATCH": str(candidate)}):
            with patch("lab.shutil.disk_usage", return_value=SimpleNamespace(free=10**15)):
                with self.assertRaisesRegex(RuntimeError, "must stay on Games2"):
                    scratch_storage(minimum_free=1)

    def test_qemu_cache_override_is_validated_and_keeps_snapshot_isolation(self):
        with patch("lab.require_qemu_image_chain", return_value=STATE / "image.qcow2"):
            with patch.dict("lab.os.environ", {"RYNIT_LAB_DISK_CACHE": "writeback"}):
                drive = qemu("image.qcow2", 4096, 4, snapshot=True)[-5]
                self.assertIn("cache=writeback", drive)
                self.assertTrue(drive.endswith(",snapshot=on"))
            with patch.dict("lab.os.environ", {"RYNIT_LAB_DISK_CACHE": "unsafe"}):
                with self.assertRaisesRegex(ValueError, "RYNIT_LAB_DISK_CACHE"):
                    qemu("image.qcow2", 4096, 4)

    def test_qemu_tcg_mode_is_opt_in_and_uses_a_portable_cpu_model(self):
        with patch("lab.require_qemu_image_chain", return_value=STATE / "image.qcow2"):
            with patch.dict("lab.os.environ", {"RYNIT_LAB_ACCEL": "tcg"}):
                args = qemu("image.qcow2", 4096, 4)
        self.assertIn("tcg,thread=multi", args)
        self.assertEqual(args[args.index("-cpu") + 1], "max")

    def test_qemu_defaults_to_kvm_and_host_cpu(self):
        with patch("lab.require_qemu_image_chain", return_value=STATE / "image.qcow2"):
            with patch.dict("lab.os.environ", {}, clear=True):
                args = qemu("image.qcow2", 4096, 4)
        self.assertIn("q35,accel=kvm", args)
        self.assertEqual(args[args.index("-cpu") + 1], "host")

    def test_qemu_argument_validation_rejects_kvm_without_device_access(self):
        args = ["qemu-system-x86_64", "-machine", "q35,accel=kvm", "-cpu", "host"]
        with patch("lab.os.access", return_value=False) as access:
            with self.assertRaisesRegex(RuntimeError, "/dev/kvm.*TCG.*competitive benchmarks"):
                validate_qemu_arguments(args)
        access.assert_called_once_with("/dev/kvm", os.R_OK | os.W_OK)

    def test_qemu_argument_validation_skips_kvm_probe_for_tcg(self):
        args = ["qemu-system-x86_64", "-machine", "q35", "-accel", "tcg,thread=multi"]
        with patch("lab.os.access") as access:
            validate_qemu_arguments(args)
        access.assert_not_called()

    def test_qemu_rejects_unknown_accelerator(self):
        with patch("lab.require_qemu_image_chain", return_value=STATE / "image.qcow2"):
            with patch.dict("lab.os.environ", {"RYNIT_LAB_ACCEL": "auto"}):
                with self.assertRaisesRegex(ValueError, "RYNIT_LAB_ACCEL"):
                    qemu("image.qcow2", 4096, 4)

    def test_qemu_final_argument_validation_rejects_external_files(self):
        outside = outside_games2_dir() / "rynit-test-extra-drive-do-not-create"
        cases = (
            ["qemu-system-x86_64", "-drive", f"if=virtio,format=raw,file={outside}"],
            ["qemu-system-x86_64", "-kernel", str(outside)],
            ["qemu-system-x86_64", "-initrd", str(outside)],
            ["qemu-system-x86_64", "-bios", str(outside)],
            ["qemu-system-x86_64", "-L", str(outside)],
        )
        for args in cases:
            with self.subTest(args=args), self.assertRaisesRegex(RuntimeError, "must stay on Games2"):
                validate_qemu_arguments(args)

    def test_qemu_final_argument_validation_checks_qcow_backing_chain(self):
        image = STATE / "extra-overlay.qcow2"
        args = ["qemu-system-x86_64", "-drive", f"if=virtio,format=qcow2,file={image}"]
        with patch("lab.require_qemu_image_chain", return_value=image) as check:
            validate_qemu_arguments(args)
        check.assert_called_once_with(image, "QEMU drive image")

    def test_supervise_rejects_external_qemu_drive_before_opening_log(self):
        outside = outside_games2_dir() / "rynit-test-supervise-drive-do-not-create"
        with TemporaryDirectory(dir=STATE) as temporary:
            log = Path(temporary) / "must-not-be-created.serial"
            args = ["qemu-system-x86_64", "-drive", f"if=virtio,format=raw,file={outside}"]
            with self.assertRaisesRegex(RuntimeError, "QEMU drive file must stay on Games2"):
                supervise(args, log, 1)
            self.assertFalse(log.exists())

    def test_supervise_rejects_inaccessible_kvm_before_opening_log(self):
        with TemporaryDirectory(dir=STATE) as temporary:
            log = Path(temporary) / "kvm-must-not-start.serial"
            args = ["qemu-system-x86_64", "-machine", "q35,accel=kvm", "-cpu", "host"]
            with patch("lab.os.access", return_value=False):
                with self.assertRaisesRegex(RuntimeError, "/dev/kvm.*TCG"):
                    supervise(args, log, 1)
            self.assertFalse(log.exists())

    def test_qemu_image_chain_rejects_backing_files_outside_games2(self):
        from lab import require_qemu_image_chain

        image = STATE / "image.qcow2"
        outside = outside_games2_dir() / "backing.qcow2"
        chain = json.dumps([
            {"filename": str(image.resolve())},
            {"filename": str(outside)},
        ])
        with patch("lab.run", return_value=SimpleNamespace(stdout=chain)):
            with self.assertRaisesRegex(RuntimeError, "VM disk image backing layer must stay on Games2"):
                require_qemu_image_chain(image)

    def test_qemu_image_chain_accepts_all_games2_layers(self):
        from lab import require_qemu_image_chain

        image = STATE / "image.qcow2"
        backing = STATE / "base.qcow2"
        chain = json.dumps([
            {"filename": str(image.resolve())},
            {"filename": str(backing.resolve())},
        ])
        with patch("lab.run", return_value=SimpleNamespace(stdout=chain)):
            self.assertEqual(require_qemu_image_chain(image), image.resolve())

    def test_qemu_image_chain_rejects_malformed_metadata(self):
        from lab import require_qemu_image_chain

        with patch("lab.run", return_value=SimpleNamespace(stdout="{}")):
            with self.assertRaisesRegex(RuntimeError, "invalid VM disk image backing chain"):
                require_qemu_image_chain(STATE / "image.qcow2")

    def test_qemu_image_chain_rejects_external_data_files_outside_games2(self):
        from lab import require_qemu_image_chain

        image = STATE / "image.qcow2"
        outside = outside_games2_dir() / "external-data.raw"
        chain = json.dumps([{
            "filename": str(image.resolve()),
            "format-specific": {"type": "qcow2", "data": {"data-file": str(outside)}},
        }])
        with patch("lab.run", return_value=SimpleNamespace(stdout=chain)):
            with self.assertRaisesRegex(RuntimeError, "VM disk image external data file must stay on Games2"):
                require_qemu_image_chain(image)

    def test_qemu_rejects_disk_and_seed_images_outside_games2(self):
        outside = outside_games2_dir()
        with self.assertRaisesRegex(RuntimeError, "VM disk image must stay on Games2"):
            qemu(outside / "rynit-test-disk-do-not-create.qcow2", 4096, 4)
        with self.assertRaisesRegex(RuntimeError, "VM seed image must stay on Games2"):
            qemu(STATE / "image.qcow2", 4096, 4,
                 seed=outside / "rynit-test-seed-do-not-create.img")

    def test_qemu_temporary_files_are_redirected_to_private_vm_state(self):
        with patch.dict(os.environ):
            os.environ.pop("CARGO_HOME", None)
            os.environ.pop("CARGO_TARGET_DIR", None)
            child_env = env()
        temporary = Path(child_env["TMPDIR"])
        cache = Path(child_env["XDG_CACHE_HOME"])
        cargo_home = Path(child_env["CARGO_HOME"])
        cargo_target = Path(child_env["CARGO_TARGET_DIR"])
        self.assertEqual(temporary.parent.resolve(), STATE.resolve())
        self.assertEqual(temporary.stat().st_uid, os.getuid())
        self.assertEqual(temporary.stat().st_mode & 0o077, 0)
        self.assertEqual(temporary.stat().st_dev, STATE.stat().st_dev)
        self.assertEqual(cache.parent.resolve(), STATE.resolve())
        self.assertEqual(cache.stat().st_uid, os.getuid())
        self.assertEqual(cache.stat().st_mode & 0o077, 0)
        self.assertEqual(cache.stat().st_dev, STATE.stat().st_dev)
        self.assertEqual(cargo_home, (STATE / "cargo-home").resolve())
        self.assertEqual(cargo_target, (STATE / "target").resolve())
        self.assertEqual(cargo_home.parent.stat().st_dev, STATE.stat().st_dev)
        self.assertEqual(cargo_target.parent.stat().st_dev, STATE.stat().st_dev)

    def test_transient_scratch_skips_a_games2_directory_without_enough_space(self):
        with TemporaryDirectory(dir=STATE) as temporary:
            root = Path(temporary)
            limited = root / "limited"
            roomy = root / "roomy"
            limited.mkdir()
            roomy.mkdir()
            free = {limited.resolve(): 12 * 1024**3, roomy.resolve(): 40 * 1024**3}
            with patch("lab.shutil.disk_usage", side_effect=lambda path: SimpleNamespace(free=free[Path(path)])):
                self.assertEqual(
                    scratch_storage(minimum_free=25 * 1024**3, candidates=(limited, roomy)),
                    roomy.resolve(),
                )

    def test_transient_scratch_fails_before_overcommitting_storage(self):
        with TemporaryDirectory(dir=STATE) as temporary:
            candidate = Path(temporary)
            with patch("lab.shutil.disk_usage", return_value=SimpleNamespace(free=1)):
                with self.assertRaisesRegex(RuntimeError, "needs at least 2.0 GiB free"):
                    scratch_storage(minimum_free=2 * 1024**3, candidates=(candidate,))

    def test_logging_test_scratch_fails_when_games2_is_full_without_ssd_fallback(self):
        with patch("lab.STATE", STATE), patch(
            "lab.shutil.disk_usage",
            return_value=SimpleNamespace(free=1024),
        ):
            with self.assertRaisesRegex(RuntimeError, "checked Games2 locations only"):
                logging_test_scratch()

    def test_atomic_artifact_copy_publishes_complete_content(self):
        with TemporaryDirectory() as source_dir, TemporaryDirectory() as destination_dir:
            source = Path(source_dir) / "kernel"
            destination = Path(destination_dir) / "kernel"
            source.write_bytes(b"complete boot artifact")
            copy_file_atomic(source, destination)
            self.assertEqual(destination.read_bytes(), source.read_bytes())
            self.assertEqual(list(Path(destination_dir).iterdir()), [destination])


class PackageDeployTests(unittest.TestCase):
    def test_artix_package_builds_can_share_a_temporary_cargo_target(self):
        package_files = (
            Path(__file__).parent.parent / "packaging/artix/PKGBUILD",
            Path(__file__).parent.parent / "packaging/artix/compat/PKGBUILD",
            Path(__file__).parent.parent / "packaging/artix/migrate/PKGBUILD",
            Path(__file__).parent.parent / "packaging/artix/gaming/PKGBUILD",
            Path(__file__).parent.parent / "packaging/artix/artix/PKGBUILD",
        )
        for path in package_files:
            with self.subTest(package=path):
                source = path.read_text()
                self.assertIn('cargo_target_dir="${CARGO_TARGET_DIR:-$srcdir/target}"', source)
                self.assertIn('--target-dir "$cargo_target_dir"', source)
                self.assertNotIn('--target-dir "$srcdir/target"', source)
                self.assertIn('"$cargo_target_dir/release/', source)
                if path.parent.name != "artix":
                    self.assertIn("CARGO_PROFILE_TEST_DEBUG=1", source)
                    self.assertIn("-C link-arg=-fuse-ld=bfd", source)
                    self.assertNotIn("-C link-arg=-fuse-ld=lld", source)

        build_script = (Path(__file__).parent / "guest-build.sh").read_text()
        self.assertIn('cargo_target_dir="$build/cargo-target"', build_script)
        self.assertGreaterEqual(build_script.count('CARGO_TARGET_DIR="$cargo_target_dir"'), 2)

    @staticmethod
    def write_packages(directory, names=("rynit", "rynit-tools", "rynit-services")):
        directory.mkdir(parents=True, exist_ok=True)
        for name in names:
            (directory / f"{name}-0.1.0-58-x86_64.pkg.tar.zst").write_bytes(b"test archive")
        return directory

    @staticmethod
    def package_metadata(archive):
        archive = Path(archive)
        package = next(name for name in (
            "rynit-services", "rynit-tools", "rynit-compat", "rynit-migrate",
            "rynit-gaming", "rynit-artix", "rynit",
        ) if archive.name.startswith(name + "-"))
        return f"pkgname = {package}\narch = x86_64\n"

    @staticmethod
    def write_zstd_package(path, package_name, arch="x86_64"):
        metadata = f"pkgname = {package_name}\narch = {arch}\n".encode()
        with tarfile.open(path, mode="w:zst") as archive:
            member = tarfile.TarInfo(".PKGINFO")
            member.size = len(metadata)
            archive.addfile(member, io.BytesIO(metadata))

    def test_reads_package_metadata_from_real_zstd_archives_without_bsdtar(self):
        with TemporaryDirectory() as temporary:
            directory = Path(temporary)
            for package_name in ("rynit", "rynit-tools", "rynit-services"):
                archive = directory / f"{package_name}-0.1.0-58-x86_64.pkg.tar.zst"
                try:
                    self.write_zstd_package(archive, package_name)
                except (tarfile.CompressionError, ModuleNotFoundError) as error:
                    self.skipTest(f"Python tarfile has no zstd writer: {error}")
            with patch("lab.shutil.which", return_value=None):
                archives = validate_package_archives(directory)
        self.assertEqual(len(archives), 3)

    def test_validates_complete_core_and_optional_package_sets(self):
        with TemporaryDirectory() as temporary:
            directory = self.write_packages(Path(temporary), ("rynit", "rynit-tools", "rynit-services", "rynit-gaming"))
            with patch("lab.read_package_metadata", side_effect=self.package_metadata):
                archives = validate_package_archives(directory)
        self.assertEqual([path.name.split("-0.1.0")[0] for path in archives],
                         ["rynit", "rynit-gaming", "rynit-services", "rynit-tools"])

    def test_optional_package_validation_does_not_require_or_reinstall_core(self):
        with TemporaryDirectory() as temporary:
            directory = self.write_packages(Path(temporary), ("rynit-gaming",))
            with patch("lab.read_package_metadata", side_effect=self.package_metadata):
                archives = validate_package_archives(directory, optional_only=True)
        self.assertEqual([path.name for path in archives],
                         ["rynit-gaming-0.1.0-58-x86_64.pkg.tar.zst"])

    def test_optional_package_validation_rejects_core_and_empty_sets(self):
        with TemporaryDirectory() as temporary:
            directory = Path(temporary)
            with self.assertRaisesRegex(RuntimeError, "at least one"):
                validate_package_archives(directory, optional_only=True)
            self.write_packages(directory, ("rynit", "rynit-gaming"))
            with patch("lab.read_package_metadata", side_effect=self.package_metadata):
                with self.assertRaisesRegex(RuntimeError, "cannot include core"):
                    validate_package_archives(directory, optional_only=True)

    def test_rejects_missing_core_unknown_duplicate_and_metadata_mismatch(self):
        with TemporaryDirectory() as temporary:
            directory = Path(temporary)
            self.write_packages(directory, ("rynit", "rynit-tools"))
            with patch("lab.read_package_metadata", side_effect=self.package_metadata):
                with self.assertRaisesRegex(RuntimeError, "core packages"):
                    validate_package_archives(directory)
            (directory / "mystery-1-x86_64.pkg.tar.zst").touch()
            with self.assertRaisesRegex(RuntimeError, "unrecognized"):
                validate_package_archives(directory)
            (directory / "mystery-1-x86_64.pkg.tar.zst").unlink()
            (directory / "rynit-0.1.0-59-x86_64.pkg.tar.zst").touch()
            with patch("lab.read_package_metadata", side_effect=self.package_metadata):
                with self.assertRaisesRegex(RuntimeError, "duplicate rynit"):
                    validate_package_archives(directory)

        with TemporaryDirectory() as temporary:
            directory = self.write_packages(Path(temporary))
            with patch("lab.read_package_metadata", return_value="pkgname = rynit-tools\narch = x86_64\n"):
                with self.assertRaisesRegex(RuntimeError, "metadata mismatch"):
                    validate_package_archives(directory)

    def test_package_deploy_stages_archives_without_host_binaries(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            package_dir = self.write_packages(root / "packages")
            target = root / "target"
            (target / "examples").mkdir(parents=True)
            for fixture in ("lab-fixture", "schedule-work", "pam-session"):
                (target / "examples" / fixture).write_bytes(b"fixture")
            stage = root / "stage"
            stage.mkdir()
            options = SimpleNamespace(
                refresh_fixtures=False,
                install_packages=package_dir,
                install_optional_packages=None,
                build_in_guest=False,
                with_extras=None,
                debug_manager_audit=False,
                desktop_guest=False,
                compare_guest=False,
            )
            with patch("lab.read_package_metadata", side_effect=self.package_metadata):
                stage_deploy(stage, options, target)
            self.assertTrue((stage / "packages-only").is_file())
            self.assertEqual(len(list((stage / "packages").glob("*.pkg.tar.zst"))), 3)
            self.assertFalse((stage / "bin/rynit").exists())
            self.assertFalse((stage / "bin/lab-fixture").exists())
            self.assertFalse((stage / "lab/display-manager-reexec-lab.target").exists())
            self.assertFalse((stage / "lab/display-manager-reexec-lab.service").exists())

    def test_package_export_filter_selects_exact_requested_package(self):
        listing = (
            "/////rynit-0.1.0-68-x86_64.pkg.tar.zst\n"
            "/////rynit-artix-0.1.0-22-x86_64.pkg.tar.zst\n"
            "/////rynit-tools-0.1.0-68-x86_64.pkg.tar.zst\n"
        )
        self.assertEqual(
            select_package_archives(listing, ("rynit-artix",)),
            ["rynit-artix-0.1.0-22-x86_64.pkg.tar.zst"],
        )
        with self.assertRaisesRegex(RuntimeError, "no archive for requested packages"):
            select_package_archives(listing, ("rynit-gaming",))
        with self.assertRaisesRegex(ValueError, "invalid package-name filter"):
            select_package_archives(listing, ("../rynit",))

    def test_guest_package_export_names_include_only_packages_built_in_this_deploy(self):
        self.assertEqual(
            guest_build_package_names(
                build_in_guest=True, rebuild_artix_package=False, with_extras="migrate"
            ),
            ("rynit", "rynit-tools", "rynit-services", "rynit-migrate"),
        )
        self.assertEqual(
            guest_build_package_names(
                build_in_guest=True, rebuild_artix_package=False, with_extras="all"
            ),
            (
                "rynit", "rynit-tools", "rynit-services", "rynit-compat",
                "rynit-migrate", "rynit-gaming", "rynit-artix",
            ),
        )
        self.assertEqual(
            guest_build_package_names(
                build_in_guest=False, rebuild_artix_package=True, with_extras=None
            ),
            ("rynit-artix",),
        )
        self.assertIsNone(
            guest_build_package_names(
                build_in_guest=False, rebuild_artix_package=False, with_extras=None
            )
        )

    def test_artix_package_only_deploy_stages_source_and_reuses_guest_helper(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            target = root / "target"
            (target / "examples").mkdir(parents=True)
            for fixture in ("lab-fixture", "schedule-work", "pam-session"):
                (target / "examples" / fixture).write_bytes(b"fixture")
            stage = root / "stage"
            stage.mkdir()
            options = SimpleNamespace(
                refresh_fixtures=False,
                install_packages=None,
                install_optional_packages=None,
                build_in_guest=False,
                rebuild_artix_package=True,
                with_extras=None,
                debug_manager_audit=False,
                desktop_guest=False,
                compare_guest=False,
            )
            stage_deploy(stage, options, target)
            self.assertTrue((stage / "artix-package-only").is_file())
            self.assertTrue((stage / "artix-source/PKGBUILD").is_file())
            self.assertTrue((stage / "artix-source/services/artix/sddm.service").is_file())
            self.assertTrue((stage / "guest-artix-package-rebuild.sh").is_file())
            deploy_script = (Path(__file__).parent / "guest-deploy.sh").read_text()
            self.assertIn('bash "$seed/guest-artix-package-rebuild.sh" "$seed"', deploy_script)
            package_script = (stage / "artix-source/PKGBUILD").read_text()
            self.assertIn("RYNIT_LAB_REUSE_ARTIX_READY_BINARY", package_script)
            guest_script = (stage / "guest-artix-package-rebuild.sh").read_text()
            self.assertIn("makepkg --nodeps --noconfirm --force --clean", guest_script)
            self.assertIn('target_version="$pkgver-$pkgrel"', guest_script)
            self.assertIn('previous_version="$pkgver-$((pkgrel - 1))"', guest_script)
            self.assertIn('pacman -Q rynit-artix) == "rynit-artix $target_version"', guest_script)
            self.assertIn('dhcpcd -4 -w -t 20 "$nic"', guest_script)
            self.assertIn("pacman -S --needed --noconfirm fakeroot desktop-file-utils", guest_script)
            self.assertNotIn("pacman -S --needed --noconfirm base-devel", guest_script)

    def test_zen2_comparison_stages_guest_build_request_not_a_host_binary(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            target = root / "target"
            (target / "examples").mkdir(parents=True)
            for fixture in ("lab-fixture", "schedule-work", "pam-session", "compare-boot"):
                (target / "examples" / fixture).write_bytes(b"fixture")
            stage = root / "stage"
            stage.mkdir()
            options = SimpleNamespace(
                refresh_fixtures=False,
                install_packages=None,
                install_optional_packages=None,
                build_in_guest=True,
                with_extras=None,
                debug_manager_audit=False,
                desktop_guest=False,
                compare_guest=True,
                compare_candidate=None,
                compare_target_cpu="znver2",
                compare_rival=None,
                compare_graph=False,
                compare_extra_units=0,
                vm_reexec_test=False,
            )
            with patch("lab.create_guest_source_archive", side_effect=lambda path: path.write_bytes(b"source")):
                stage_deploy(stage, options, target)
            self.assertEqual((stage / "compare-target-cpu").read_text(), "znver2\n")
            self.assertTrue((stage / "source.tar").is_file())
            self.assertFalse((stage / "compare/candidate/rynit").exists())
            build_script = (Path(__file__).parent / "guest-build.sh").read_text()
            self.assertIn("-C target-cpu=$target_cpu", build_script)
            self.assertIn("portable_sha256=%s candidate_sha256=%s", build_script)
            self.assertEqual(
                build_script.count(
                    'env TMPDIR="$test_tmp" CARGO_TARGET_DIR="$cargo_target_dir"'
                ),
                2,
            )
            self.assertIn("rm -rf -- \"$test_tmp\"", build_script)
            deploy_script = (Path(__file__).parent / "guest-deploy.sh").read_text()
            self.assertIn("/run/rynit-compare-candidate/rynit", deploy_script)
            self.assertIn("/usr/lib/rynit/compare/candidate/rynit", deploy_script)

    def test_allocator_comparison_stages_secure_mimalloc_guest_build(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            target = root / "target"
            (target / "examples").mkdir(parents=True)
            for fixture in ("lab-fixture", "schedule-work", "pam-session", "compare-boot"):
                (target / "examples" / fixture).write_bytes(b"fixture")
            stage = root / "stage"
            stage.mkdir()
            options = SimpleNamespace(
                refresh_fixtures=False,
                install_packages=None,
                install_optional_packages=None,
                build_in_guest=True,
                with_extras=None,
                debug_manager_audit=False,
                desktop_guest=False,
                compare_guest=True,
                compare_candidate=None,
                compare_target_cpu=None,
                compare_allocator="mimalloc-secure",
                compare_rival=None,
                compare_graph=False,
                compare_extra_units=0,
                vm_reexec_test=False,
            )
            with patch("lab.create_guest_source_archive", side_effect=lambda path: path.write_bytes(b"source")):
                stage_deploy(stage, options, target)
            self.assertEqual((stage / "compare-allocator").read_text(), "mimalloc-secure\n")
            self.assertTrue((stage / "source.tar").is_file())
            build_script = (Path(__file__).parent / "guest-build.sh").read_text()
            self.assertIn("--features allocator-mimalloc", build_script)
            self.assertIn('export CC="/usr/bin/cc -B/usr/bin"', build_script)
            self.assertIn("cc=%s default_sha256=%s candidate_sha256=%s", build_script)
            self.assertIn("RYNIT_COMPARE_ALLOCATOR_CANDIDATE_READY", build_script)
            deploy_script = (Path(__file__).parent / "guest-deploy.sh").read_text()
            self.assertIn("RYNIT_COMPARE_ALLOCATOR_CANDIDATE_STAGED", deploy_script)
            self.assertIn("candidate_sha=$(sha256sum /usr/lib/rynit/compare/candidate/rynit", deploy_script)

    def test_openrc_desktop_deploy_stages_disposable_init_and_native_setup(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            target = root / "target"
            (target / "examples").mkdir(parents=True)
            for fixture in ("lab-fixture", "schedule-work", "pam-session", "compare-boot"):
                (target / "examples" / fixture).write_bytes(b"fixture")
            stage = root / "stage"
            stage.mkdir()
            options = SimpleNamespace(
                refresh_fixtures=True,
                install_packages=None,
                install_optional_packages=None,
                build_in_guest=False,
                with_extras=None,
                debug_manager_audit=False,
                desktop_guest=False,
                compare_guest=True,
                compare_rival="openrc",
                compare_candidate=None,
                compare_target_cpu=None,
                compare_allocator=None,
                compare_graph=False,
                compare_extra_units=0,
                desktop_openrc=True,
                vm_reexec_test=False,
            )
            stage_deploy(stage, options, target)
            self.assertTrue((stage / "desktop-openrc").is_file())
            self.assertTrue((stage / "guest-openrc-desktop-setup.sh").is_file())
            self.assertTrue((stage / "guest-openrc-desktop-init.sh").is_file())
            deploy_script = (Path(__file__).parent / "guest-deploy.sh").read_text()
            self.assertIn(
                'bash "$seed/guest-openrc-desktop-setup.sh" "$seed/guest-openrc-desktop-init.sh"',
                deploy_script,
            )
            setup_script = (stage / "guest-openrc-desktop-setup.sh").read_text()
            self.assertIn("pacman-key --verify", setup_script)
            self.assertNotIn("pacman -S --noconfirm", setup_script)
            self.assertIn("check completed by the Artix initramfs", setup_script)
            self.assertIn("/proc/sys/kernel/hostname", setup_script)
            self.assertIn("chmod 755 /etc/init.d/fsck /etc/init.d/root /etc/init.d/rynit-openrc-hostname", setup_script)
            openrc_fixture = (stage / "guest-compare-openrc.sh").read_text()
            self.assertEqual(openrc_fixture.count("ln -sfn /etc/init.d/"), 4)

    def test_s6_desktop_deploy_stages_native_service_inspection(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            target = root / "target"
            (target / "examples").mkdir(parents=True)
            for fixture in ("lab-fixture", "schedule-work", "pam-session", "compare-boot"):
                (target / "examples" / fixture).write_bytes(b"fixture")
            stage = root / "stage"
            stage.mkdir()
            options = SimpleNamespace(
                refresh_fixtures=True,
                install_packages=None,
                install_optional_packages=None,
                build_in_guest=False,
                with_extras=None,
                debug_manager_audit=False,
                desktop_guest=False,
                compare_guest=True,
                compare_rival="s6",
                compare_candidate=None,
                compare_target_cpu=None,
                compare_allocator=None,
                compare_graph=False,
                compare_extra_units=0,
                desktop_s6=True,
                vm_reexec_test=False,
            )
            stage_deploy(stage, options, target)
            self.assertTrue((stage / "desktop-s6").is_file())
            self.assertTrue((stage / "guest-s6-desktop-setup.sh").is_file())
            self.assertTrue((stage / "guest-s6-desktop-init.sh").is_file())
            deploy_script = (Path(__file__).parent / "guest-deploy.sh").read_text()
            self.assertIn('bash "$seed/guest-s6-desktop-setup.sh"', deploy_script)
            setup_script = (stage / "guest-s6-desktop-setup.sh").read_text()
            self.assertIn("dbus-s6 elogind-s6 s6-scripts", setup_script)
            self.assertIn("pacman-key --verify", setup_script)
            self.assertIn("s6-rc-compile -v 2", setup_script)
            self.assertIn("RYNIT_S6_DESKTOP_SYSTEM_READY", setup_script)
            self.assertIn("s6-rc -u -t 60000 change rynit-desktop-login", setup_script)

    def test_runit_desktop_deploy_stages_signed_native_services_without_package_install(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            target = root / "target"
            (target / "examples").mkdir(parents=True)
            for fixture in ("lab-fixture", "schedule-work", "pam-session", "compare-boot"):
                (target / "examples" / fixture).write_bytes(b"fixture")
            stage = root / "stage"
            stage.mkdir()
            options = SimpleNamespace(
                refresh_fixtures=True,
                install_packages=None,
                install_optional_packages=None,
                build_in_guest=False,
                with_extras=None,
                debug_manager_audit=False,
                desktop_guest=False,
                compare_guest=True,
                compare_rival="runit",
                compare_candidate=None,
                compare_target_cpu=None,
                compare_allocator=None,
                compare_graph=False,
                compare_extra_units=0,
                desktop_runit=True,
                vm_reexec_test=False,
            )
            stage_deploy(stage, options, target)
            self.assertTrue((stage / "desktop-runit").is_file())
            self.assertTrue((stage / "guest-runit-desktop-setup.sh").is_file())
            self.assertTrue((stage / "guest-runit-desktop-init.sh").is_file())
            deploy_script = (Path(__file__).parent / "guest-deploy.sh").read_text()
            self.assertIn('install -m755 "$seed/guest-runit-desktop-init.sh" /usr/lib/rynit/guest-runit-desktop-init', deploy_script)
            self.assertIn('bash "$seed/guest-runit-desktop-setup.sh"', deploy_script)
            setup_script = (stage / "guest-runit-desktop-setup.sh").read_text()
            self.assertIn("packages=(runit runit-rc dbus-runit elogind-runit)", setup_script)
            self.assertIn("runsv runsvchdir runsvdir", setup_script)
            self.assertIn("pacman-key --verify", setup_script)
            self.assertNotIn("pacman -S --noconfirm", setup_script)
            self.assertIn("RYNIT_RUNIT_DESKTOP_SYSTEM_READY", setup_script)
            runit_setup = (stage / "guest-compare-runit.sh").read_text()
            self.assertIn('ln -sfn "/run/rynit-compare/supervise/$name"', runit_setup)

    def test_saved_test_package_deploy_includes_reexec_fixtures(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            package_dir = self.write_packages(root / "packages")
            target = root / "target"
            (target / "examples").mkdir(parents=True)
            for fixture in ("lab-fixture", "schedule-work", "pam-session"):
                (target / "examples" / fixture).write_bytes(b"fixture")
            stage = root / "stage"
            stage.mkdir()
            options = SimpleNamespace(
                refresh_fixtures=False,
                install_packages=package_dir,
                install_optional_packages=None,
                build_in_guest=False,
                with_extras=None,
                debug_manager_audit=False,
                desktop_guest=False,
                compare_guest=False,
                vm_reexec_test=True,
            )
            with patch("lab.read_package_metadata", side_effect=self.package_metadata):
                stage_deploy(stage, options, target)
            self.assertTrue((stage / "packages-only").is_file())
            self.assertTrue((stage / "lab/reexec-desktop-lab.target").is_file())
            self.assertTrue((stage / "lab/reexec-desktop-trigger.service").is_file())
            self.assertTrue((stage / "lab/display-manager-reexec-lab.target").is_file())
            self.assertTrue((stage / "lab/display-manager-reexec-lab.service").is_file())
            self.assertFalse((stage / "with-vm-reexec-test").exists())
            self.assertFalse((stage / "bin/rynit").exists())

    def test_guest_package_install_removes_only_unowned_legacy_core_binaries(self):
        script = (Path(__file__).parent / "guest-deploy.sh").read_text()
        self.assertIn(
            'install -m755 "$seed/guest-reexec-calendar.sh" /usr/lib/rynit/guest-reexec-calendar.sh',
            script,
        )
        self.assertIn(
            'install -m755 "$seed/guest-reexec-path.sh" /usr/lib/rynit/guest-reexec-path.sh',
            script,
        )
        cleanup = script.split("remove_unowned_legacy_core_binaries() {", 1)[1].split("\n}", 1)[0]
        self.assertIn("pacman -Qo \"$path\"", cleanup)
        self.assertIn("rm -- \"$path\"", cleanup)
        package_branch = script.split('elif [[ -f "$seed/packages-only" ]]; then', 1)[1]
        package_branch = package_branch.split('elif [[ -f "$seed/build-in-guest" ]]; then', 1)[0]
        self.assertIn("remove_unowned_legacy_core_binaries", package_branch)
        self.assertIn("--overwrite '/usr/lib/rynit/*'", package_branch)

    def test_optional_package_deploy_stages_only_the_optional_archive(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            package_dir = self.write_packages(root / "packages", ("rynit-gaming",))
            target = root / "target"
            (target / "examples").mkdir(parents=True)
            for fixture in ("lab-fixture", "schedule-work", "pam-session"):
                (target / "examples" / fixture).write_bytes(b"fixture")
            stage = root / "stage"
            stage.mkdir()
            options = SimpleNamespace(
                refresh_fixtures=False,
                install_packages=None,
                install_optional_packages=package_dir,
                build_in_guest=False,
                with_extras=None,
                debug_manager_audit=False,
                desktop_guest=False,
                compare_guest=False,
            )
            with patch("lab.read_package_metadata", side_effect=self.package_metadata):
                stage_deploy(stage, options, target)
            self.assertTrue((stage / "optional-packages-only").is_file())
            staged = list((stage / "packages").glob("*.pkg.tar.zst"))
            self.assertEqual([path.name for path in staged],
                             ["rynit-gaming-0.1.0-58-x86_64.pkg.tar.zst"])

    def test_gaming_guest_setup_provisions_its_test_only_python_dependency(self):
        script = (Path(__file__).parent / "guest-gaming-setup.sh").read_text()
        self.assertIn('if ! pacman -Q python >/dev/null 2>&1; then', script)
        self.assertIn('dhcpcd -4 -w -t 20 "$nic"', script)
        self.assertIn('pacman -Syu --noconfirm --needed python', script)
        self.assertIn('dhcpcd -4 -x "$nic" || true', script)

    def test_optional_sddm_runtime_directory_is_created_only_by_sddm_service(self):
        root = Path(__file__).parent.parent
        package = (root / "packaging/artix/artix/PKGBUILD").read_text()
        service = (root / "services/artix/sddm.service").read_text()
        self.assertIn("depends=(rynit-services glibc dbus udev etmpfiles coreutils)", package)
        self.assertIn(
            "ExecStartPre=/usr/bin/install -d -m0755 -o sddm -g sddm /run/sddm",
            service,
        )
        self.assertNotIn(
            'install -Dm644 "$startdir/packaging/artix/artix/rynit-sddm.conf"',
            package,
        )
        self.assertFalse((root / "packaging/artix/artix/rynit-sddm.conf").exists())

    def test_display_manager_test_removes_precreated_sddm_directory_before_start(self):
        root = Path(__file__).parent.parent
        script = (root / "vm/guest-display-manager.sh").read_text()
        harness = (root / "vm/lab.py").read_text()
        self.assertIn("rynit.display-manager-probe-sddm-prestart=1", harness)
        self.assertIn("RYNIT_SDDM_PRESTART_PROBE_REMOVED path=/run/sddm", script)
        self.assertIn("rmdir /run/sddm", script)
        self.assertIn("RYNIT_SDDM_PRESTART_READY uid=$actual_uid gid=$actual_gid", script)
        self.assertIn('rynctl is-active sddm.service >/dev/null 2>&1', script)


class DesktopResourcesTests(unittest.TestCase):
    def test_graph_report_survives_interleaved_dbus_output(self):
        graph = '{"units":[{"unit":"labwc-session.target","ready_ms":25,"state":"active"}]}'
        data = (b'RYNIT_DESKTOP_GRAPH dbus-daemon: service activation started\n'
                + graph.encode() + b'\nRYNIT_DESKTOP_READY\n'
                + b'RYNIT_DESKTOP_SCHEDULER policy=static estimates=0\n')
        for pid, role in enumerate(("rynit", "dbus", "labwc", "pipewire", "wireplumber"), 10):
            data += f"RYNIT_DESKTOP_RESOURCE role={role} pid={pid} rss_kib=30 pss_kib=20 threads=1\n".encode()
        report = {"desktop_shutdown_ms": 50, "desktop_shutdown_begin_ms": 45}
        desktop_resources(data, report)
        self.assertEqual(report["desktop_manager_ready_ms"], 25)

    def test_aggregates_only_distinct_profile_processes(self):
        data = (b'RYNIT_DESKTOP_GRAPH {"units":[{"unit":"labwc-session.target","ready_ms":25,"state":"active"}]}\r\n'
                b'RYNIT_DESKTOP_SCHEDULER policy=static estimates=0\r\n')
        for pid, role in enumerate(("rynit", "dbus", "labwc", "pipewire", "wireplumber"), 10):
            data += f"RYNIT_DESKTOP_RESOURCE role={role} pid={pid} rss_kib=30 pss_kib=20 threads=1\r\n".encode()
        report = {"desktop_shutdown_ms": 50, "desktop_shutdown_begin_ms": 45}
        desktop_resources(data, report)
        self.assertEqual(report["desktop_manager_ready_ms"], 25)
        self.assertEqual(report["desktop_rss_kib"], 150)
        self.assertEqual(report["desktop_pss_kib"], 100)
        self.assertEqual(report["desktop_threads"], 5)
        self.assertEqual(report["desktop_teardown_ms"], 5)
        self.assertEqual(report["desktop_scheduler"], "static")
        self.assertEqual(report["desktop_estimates"], 0)
        with self.assertRaisesRegex(ValueError, "ambiguous"):
            desktop_resources(data.replace(b"pid=14", b"pid=13"), report)

    def test_adaptive_desktop_requires_learned_estimates(self):
        data = (b'RYNIT_DESKTOP_GRAPH {"units":[{"unit":"labwc-session.target","ready_ms":25,"state":"active"}]}\n'
                b'RYNIT_DESKTOP_SCHEDULER policy=adaptive estimates=2\n')
        for pid, role in enumerate(("rynit", "dbus", "labwc", "pipewire", "wireplumber"), 10):
            data += f"RYNIT_DESKTOP_RESOURCE role={role} pid={pid} rss_kib=30 pss_kib=20 threads=1\n".encode()
        report = {"desktop_shutdown_ms": 50, "desktop_shutdown_begin_ms": 45}
        desktop_resources(data, report, expected_schedule="adaptive", require_profile=True)
        self.assertEqual(report["desktop_estimates"], 2)
        with self.assertRaisesRegex(ValueError, "trained profile"):
            desktop_resources(data.replace(b"estimates=2", b"estimates=0"),
                              {"desktop_shutdown_ms": 50, "desktop_shutdown_begin_ms": 45},
                              expected_schedule="adaptive", require_profile=True)

    def test_training_report_counts_saved_durations_separately_from_loaded_estimates(self):
        data = (b'RYNIT_DESKTOP_GRAPH {"units":[{"unit":"labwc-session.target","ready_ms":25,"state":"active"}]}\n'
                b'RYNIT_DESKTOP_SCHEDULER policy=static estimates=0\n'
                b'RYNIT_DESKTOP_SCHEDULER_PROFILE Recorded 6 startup durations for desktop-test.target (4 CPUs, 4 jobs)\n')
        for pid, role in enumerate(("rynit", "dbus", "labwc", "pipewire", "wireplumber"), 10):
            data += f"RYNIT_DESKTOP_RESOURCE role={role} pid={pid} rss_kib=30 pss_kib=20 threads=1\n".encode()
        report = {"desktop_shutdown_ms": 50, "desktop_shutdown_begin_ms": 45}
        desktop_resources(data, report, trained=True)
        self.assertEqual(report["desktop_estimates"], 0)
        self.assertEqual(report["desktop_samples_recorded"], 6)
        self.assertEqual(report["desktop_training_cpus"], 4)
        self.assertEqual(report["desktop_training_jobs"], 4)

    def test_scheduler_record_survives_serial_output_interleaving(self):
        data = (b'RYNIT_DESKTOP_GRAPH {"units":[{"unit":"labwc-session.target","ready_ms":25,"state":"active"}]}\n'
                b'dbus-daemon: activated service RYNIT_DESKTOP_SCHEDULER policy=static estimates=0\n')
        for pid, role in enumerate(("rynit", "dbus", "labwc", "pipewire", "wireplumber"), 10):
            data += f"RYNIT_DESKTOP_RESOURCE role={role} pid={pid} rss_kib=30 pss_kib=20 threads=1\n".encode()
        report = {"desktop_shutdown_ms": 50, "desktop_shutdown_begin_ms": 45}
        desktop_resources(data, report)
        self.assertEqual(report["desktop_scheduler"], "static")
        self.assertEqual(report["desktop_estimates"], 0)


class EnduranceLogTests(unittest.TestCase):
    @staticmethod
    def serial(*, missing=None, changed_fd=None, rss=None, summary=False):
        lines = []
        for sample in range(1, 61):
            if sample == missing:
                continue
            fds = 13 if sample == changed_fd else 12
            resident = rss if sample == 60 and rss is not None else 3500
            lines.append(
                f"RYNIT_ENDURANCE_SAMPLE sample={sample:02d} fds={fds} "
                f"rss_kib={resident} pss_kib=2139 threads=1"
            )
        if summary:
            lines.append(
                "RYNIT_ENDURANCE_SUMMARY samples=60 baseline_fds=12 final_fds=12 "
                "baseline_rss_kib=3500 max_rss_kib=3500 final_rss_kib=3500 "
                "baseline_pss_kib=2139 max_pss_kib=2139 final_pss_kib=2139 lifecycle_runs=610"
            )
        return "\n".join(lines)

    def test_accepts_complete_samples_when_poweroff_truncates_final_summary(self):
        report = verify_endurance_samples(self.serial())
        self.assertEqual(report["endurance_samples"], 60)
        self.assertEqual(report["endurance_pid1_fds"], 12)
        self.assertEqual(report["endurance_pid1_rss_kib"], {"first": 3500, "maximum": 3500, "last": 3500})
        self.assertFalse(report["endurance_summary_complete"])

    def test_validates_complete_summary_when_available(self):
        report = verify_endurance_samples(self.serial(summary=True))
        self.assertTrue(report["endurance_summary_complete"])
        self.assertEqual(report["endurance_lifecycle_runs"], 610)

    def test_rejects_missing_or_unstable_samples(self):
        with self.assertRaisesRegex(RuntimeError, "all 60 samples"):
            verify_endurance_samples(self.serial(missing=41))
        with self.assertRaisesRegex(RuntimeError, "file descriptor count changed"):
            verify_endurance_samples(self.serial(changed_fd=41))

    def test_rejects_memory_growth_over_eight_mib(self):
        with self.assertRaisesRegex(RuntimeError, "8 MiB growth bound"):
            verify_endurance_samples(self.serial(rss=3500 + 8193))


class RestartStormLogTests(unittest.TestCase):
    def test_accepts_one_complete_restart_storm_record(self):
        record = (
            "ttyS0 login: RYNIT_RESTART_STORM_VERIFIED units=8 retries_each=6 "
            "manager_responsive=1 pid1_fds_stable=1 pid1_same=1 "
            "memory_pressure=1 memory_psi_delta_us=350\r\n"
        )
        self.assertEqual(
            verify_restart_storm(record.encode()),
            {"units": 8, "retries_each": 6, "manager_responsive": True,
             "pid1_fds_stable": True, "pid1_same": True,
             "memory_pressure": True, "memory_psi_delta_us": 350},
        )

    def test_rejects_missing_duplicate_or_incomplete_restart_storm_records(self):
        record = (
            "RYNIT_RESTART_STORM_VERIFIED units=8 retries_each=6 "
            "manager_responsive=1 pid1_fds_stable=1 pid1_same=1 "
            "memory_pressure=1 memory_psi_delta_us=350\n"
        )
        for value in (
            "",
            record + record,
            record.replace("manager_responsive=1", "manager_responsive=0"),
            record.replace("memory_pressure=1", "memory_pressure=0"),
        ):
            with self.subTest(value=value):
                with self.assertRaisesRegex(RuntimeError, "exactly one complete"):
                    verify_restart_storm(value)
        with self.assertRaisesRegex(RuntimeError, "unexpected service count or retry budget"):
            verify_restart_storm(record.replace("retries_each=6", "retries_each=5"))
        with self.assertRaisesRegex(RuntimeError, "no measured memory-pressure stall"):
            verify_restart_storm(record.replace("memory_psi_delta_us=350", "memory_psi_delta_us=0"))


class ReloadConfigRecoveryLogTests(unittest.TestCase):
    DIAGNOSTIC = "RYNIT_RELOAD_CONFIG_DIAGNOSTIC unknown_directive=1\r\n"
    RECORD = (
        "RYNIT_RELOAD_CONFIG_RECOVERY invalid_rejected=1 prior_active=1 "
        "pid_preserved=1 repaired_reload=1 repaired_unit_active=1\r\n"
    )

    def test_accepts_one_complete_recovery_record(self):
        self.assertEqual(
            verify_reload_config_recovery((self.DIAGNOSTIC + self.RECORD).encode()),
            {"malformed_config_rejected": True, "malformed_directive_diagnostic": True,
             "prior_service_active": True,
             "prior_service_pid_preserved": True, "repaired_config_reloaded": True,
             "repaired_unit_activated": True},
        )

    def test_rejects_missing_duplicate_or_incomplete_records(self):
        for value in (
            "",
            self.DIAGNOSTIC + self.RECORD + self.RECORD,
            self.DIAGNOSTIC + self.RECORD.replace("prior_active=1", "prior_active=0"),
            self.DIAGNOSTIC + self.RECORD.replace("pid_preserved=1", "pid_preserved=0"),
            self.DIAGNOSTIC + self.RECORD.replace("repaired_reload=1", "repaired_reload=0"),
            self.RECORD,
            self.DIAGNOSTIC + self.DIAGNOSTIC + self.RECORD,
        ):
            with self.subTest(value=value):
                with self.assertRaises(RuntimeError):
                    verify_reload_config_recovery(value)


class MemoryProfileTests(unittest.TestCase):
    def test_mapping_totals_match_the_kernel_rollup(self):
        console = "\n".join((
            "RYNIT_PID1_MAP name=/usr/bin/rynit rss_kib=1200 pss_kib=900",
            "RYNIT_PID1_MAP name=libc.so.6 rss_kib=800 pss_kib=400",
            "RYNIT_PID1_MAP name=[heap] rss_kib=400 pss_kib=300",
            "RYNIT_PID1_MAP_SUMMARY maps=3 rss_kib=2400 pss_kib=1600",
            "RYNIT_PID1_ROLLUP rss_kib=2400 pss_kib=1601",
        ))
        report = verify_memory_profile(console)
        self.assertEqual(report["pid1_mapping_count"], 3)
        self.assertEqual(report["pid1_pss_kib"], 1601)
        self.assertEqual(report["pid1_mappings"][0]["name"], "/usr/bin/rynit")

    def test_rejects_truncated_or_inconsistent_mapping_reports(self):
        with self.assertRaisesRegex(RuntimeError, "no mapping records"):
            verify_memory_profile("RYNIT_PID1_MAP_SUMMARY maps=2 rss_kib=1 pss_kib=1\n")
        mismatch = "\n".join((
            "RYNIT_PID1_MAP name=/usr/bin/rynit rss_kib=1200 pss_kib=900",
            "RYNIT_PID1_MAP_SUMMARY maps=1 rss_kib=1200 pss_kib=900",
            "RYNIT_PID1_ROLLUP rss_kib=1200 pss_kib=1000",
        ))
        with self.assertRaisesRegex(RuntimeError, "do not match smaps_rollup"):
            verify_memory_profile(mismatch)


class GamingFrameSampleTests(unittest.TestCase):
    def test_complete_cpu_samples_are_summarized_and_persisted(self):
        lines = []
        for pair in range(1, 31):
            for profile, scale in (("balanced", 100), ("performance", 90)):
                lines.append(
                    "RYNIT_GAMING_FRAME_SAMPLE "
                    + json.dumps({
                        "pair": pair,
                        "profile": profile,
                        "p50_ns": scale,
                        "p95_ns": scale * 2,
                        "p99_ns": scale * 3,
                        "checksum": 1,
                    })
                )
        with TemporaryDirectory(dir=STATE) as temporary:
            serial = Path(temporary) / "gaming.serial"
            serial.write_text("\n".join(lines) + "\n")
            report = {"qemu_status": 0}
            update_gaming_report(serial, report)
            saved = json.loads(serial.with_suffix(".json").read_text())
        self.assertEqual(saved["gaming_frame_pairs"], 30)
        self.assertEqual(saved["performance_p99_lower_pairs"], 30)
        self.assertEqual(saved["performance_minus_balanced_p99_median_ns"], -30)
        self.assertIn("not game FPS", saved["gaming_frame_benchmark_scope"])
        self.assertEqual(saved["gaming_frame_execution_mode"], "kvm-benchmark")

    def test_tcg_samples_are_marked_as_functional_diagnostics(self):
        lines = ["RYNIT_GAMING_FRAME_MODE type=tcg-functional pairs=2 samples=4"]
        for pair in range(1, 3):
            for profile, scale in (("balanced", 100), ("performance", 95)):
                lines.append(
                    "RYNIT_GAMING_FRAME_SAMPLE "
                    + json.dumps({
                        "pair": pair,
                        "profile": profile,
                        "p50_ns": scale,
                        "p95_ns": scale * 2,
                        "p99_ns": scale * 3,
                        "checksum": 1,
                    })
                )
        with TemporaryDirectory(dir=STATE) as temporary:
            serial = Path(temporary) / "gaming.serial"
            serial.write_text("\n".join(lines) + "\n")
            report = {}
            update_gaming_report(serial, report)
        self.assertEqual(report["gaming_frame_pairs"], 2)
        self.assertEqual(report["gaming_frame_execution_mode"], "tcg-functional")
        self.assertIn("TCG diagnostic", report["gaming_frame_benchmark_scope"])

    def test_incomplete_cpu_samples_are_rejected(self):
        lines = []
        for pair in range(1, 30):
            for profile in ("balanced", "performance"):
                lines.append(
                    "RYNIT_GAMING_FRAME_SAMPLE "
                    + json.dumps({
                        "pair": pair,
                        "profile": profile,
                        "p50_ns": 10,
                        "p95_ns": 20,
                        "p99_ns": 30,
                        "checksum": 1,
                    })
                )
        with TemporaryDirectory(dir=STATE) as temporary:
            serial = Path(temporary) / "gaming.serial"
            serial.write_text("\n".join(lines) + "\n")
            with self.assertRaisesRegex(ValueError, "did not complete all 30 pairs"):
                update_gaming_report(serial, {})


class SerialSupervisionTests(unittest.TestCase):
    def test_readiness_marker_sharing_login_prompt_line_is_recorded(self):
        program = (
            "print('rynit-lab login: RYNIT_READY target=interactive-lab.target "
            "init_ms=17 elapsed_ms=1443', flush=True)"
        )
        with TemporaryDirectory(dir=STATE) as temporary:
            serial = Path(temporary) / "serial.log"
            report = supervise([sys.executable, "-c", program], serial, 3)
            self.assertEqual(report["target"], "interactive-lab.target")
            self.assertEqual(report["manager_init_ms"], 17)
            self.assertEqual(report["target_ready_ms"], 1443)
            self.assertIn("host_target_signal_ms", report)
            self.assertIn("console_login_ms", report)
            self.assertEqual(report["qemu_status"], 0)
            self.assertIsNone(report["error"])

    def test_success_marker_sharing_login_prompt_line_is_recorded(self):
        program = "print('rynit-lab login: RYNIT_GRAPH_STALE_COMPLETE', flush=True)"
        with TemporaryDirectory(dir=STATE) as temporary:
            serial = Path(temporary) / "serial.log"
            report = supervise(
                [sys.executable, "-c", program], serial, 3,
                success="RYNIT_GRAPH_STALE_COMPLETE",
            )
        self.assertIn("success_ms", report)
        self.assertIn("console_login_ms", report)
        self.assertEqual(report["qemu_status"], 0)
        self.assertIsNone(report["error"])

    def test_success_marker_at_unterminated_login_prompt_tail_is_recorded(self):
        program = (
            "import sys; sys.stdout.write('rynit-lab login: RYNIT_GRAPH_STALE_COMPLETE'); "
            "sys.stdout.flush()"
        )
        with TemporaryDirectory(dir=STATE) as temporary:
            serial = Path(temporary) / "serial.log"
            report = supervise(
                [sys.executable, "-c", program], serial, 3,
                success="RYNIT_GRAPH_STALE_COMPLETE",
            )
        self.assertIn("success_ms", report)
        self.assertIn("console_login_ms", report)
        self.assertEqual(report["qemu_status"], 0)
        self.assertIsNone(report["error"])

    def test_success_reply_is_sent_once_after_marker(self):
        program = (
            "import sys; print('READY', flush=True); "
            "assert sys.stdin.readline() == 'continue\\n'; "
            "print('READY', flush=True); "
            "import select; assert not select.select([sys.stdin], [], [], 0.1)[0]; "
            "print('DONE', flush=True)"
        )
        with TemporaryDirectory() as temporary:
            serial = Path(temporary) / "serial.log"
            report = supervise(
                [sys.executable, "-c", program], serial, 3,
                success="READY", success_reply="continue\n",
            )
            self.assertIn("success_ms", report)
            self.assertEqual(report["qemu_status"], 0)
            self.assertIn("DONE", serial.read_text())


class ShutdownRecordTests(unittest.TestCase):
    def parse(self, *lines):
        pending = None
        report = {}
        for line in lines:
            _, pending = shutdown_record(line, report, pending)
        return report

    def test_complete_record(self):
        report = self.parse(
            "RYNIT_SHUTDOWN_SYNCED forced=true root_read_only=false managed_mounts_remaining=5"
        )
        self.assertEqual(report, {
            "shutdown_forced": True,
            "shutdown_root_read_only": False,
            "managed_mounts_remaining": 5,
        })

    def test_begin_and_synced_console_writes_interleaved(self):
        report = self.parse(
            "RYNIT_SHUTDOWN_BRYNIT_SHUTDOWN_SYNCED forced=false "
            "root_read_only=true managed_mounts_remaining=0"
        )
        self.assertEqual(report, {
            "shutdown_forced": False,
            "shutdown_root_read_only": True,
            "managed_mounts_remaining": 0,
        })

    def test_unrelated_prefix_cannot_claim_shutdown(self):
        report = self.parse(
            "service output RYNIT_SHUTDOWN_SYNCED forced=false "
            "root_read_only=true managed_mounts_remaining=0"
        )
        self.assertEqual(report, {})

    def test_kernel_message_between_marker_fields(self):
        mixed = "RYNIT_SHUTDOWN_SYNCED forced=false root_read_only=true managed_mounts_remaining=[    6.575775] reboot: Power down"
        self.assertIsNotNone(KERNEL_POWEROFF.search(mixed))
        report = self.parse(mixed, "0")
        self.assertEqual(report, {
            "shutdown_forced": False,
            "shutdown_root_read_only": True,
            "managed_mounts_remaining": 0,
        })

    def test_kernel_message_inside_root_field(self):
        report = self.parse(
            "RYNIT_SHUTDOWN_SYNCED forced=false root[    1.281008] reboot: Power down",
            "_read_only=true managed_mounts_remaining=0",
        )
        self.assertEqual(report, {
            "shutdown_forced": False,
            "shutdown_root_read_only": True,
            "managed_mounts_remaining": 0,
        })

    def test_kernel_message_splits_shutdown_marker(self):
        report = self.parse(
            "RYNIT_S[    8.106683][    T1] reboot: Power down",
            "HUTDOWN_SYNCED forced=false root_read_only=true managed_mounts_remaining=0",
        )
        self.assertEqual(report, {
            "shutdown_forced": False,
            "shutdown_root_read_only": True,
            "managed_mounts_remaining": 0,
        })

    def test_kernel_message_immediately_before_field_separator(self):
        mixed = "RYNIT_SHUTDOWN_SYNCED forced=false root_read_only=true[   10.854721] reboot: Power down"
        field = " managed_mounts_remaining=0"
        self.assertEqual(self.parse(mixed, field)["managed_mounts_remaining"], 0)
        _, pending = shutdown_record(mixed, {}, None)
        self.assertEqual(shutdown_at_eof(field.encode(), pending)["managed_mounts_remaining"], 0)

    def test_kernel_task_id_can_split_a_shutdown_field(self):
        self.assertEqual(
            self.parse(
                "RYNIT_SHUTDOWN_SYNCED forced=false root[    8.982446][    T1] reboot: Power down",
                "_read_only=true managed_mounts_remaining=0",
            )["managed_mounts_remaining"],
            0,
        )

    def test_read_boundary_between_cr_and_lf_preserves_pending_record(self):
        report = self.parse(
            "RYNIT_SHUTDOWN_SYNCED forced=false root_read_only=true managed_mounts_r[   10.780489] reboot: Power down",
            "",
            "emaining=0",
        )
        self.assertEqual(report["managed_mounts_remaining"], 0)

    def test_accepts_only_a_complete_zero_count_at_poweroff_eof(self):
        prefix = "RYNIT_SHUTDOWN_SYNCED forced=false root_read_only=true managed_mounts_r"
        self.assertEqual(shutdown_at_eof(b"emaining=0", prefix), {
            "shutdown_forced": False,
            "shutdown_root_read_only": True,
            "managed_mounts_remaining": 0,
        })
        self.assertEqual(shutdown_at_eof(b"emaining=1", prefix), {})
        self.assertEqual(shutdown_at_eof(b"emaining=", prefix), {})

    def test_legacy_or_incomplete_record_cannot_prove_mount_cleanup(self):
        for line in (
            "RYNIT_SHUTDOWN_SYNCED forced=false root_read_only=true",
            "RYNIT_SHUTDOWN_SYNCED forced=false root_read_only=true managed_mounts_remaining=",
        ):
            self.assertNotIn("managed_mounts_remaining", self.parse(line, "unrelated output", "0"))

    def test_message_between_count_digits(self):
        report = self.parse(
            "RYNIT_SHUTDOWN_SYNCED forced=false root_read_only=true managed_mounts_remaining=1[    6.575775] reboot: Power down",
            "2",
        )
        self.assertEqual(report["managed_mounts_remaining"], 12)


if __name__ == "__main__":
    unittest.main()
