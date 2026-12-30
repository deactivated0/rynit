#!/usr/bin/env python3
"""Unprivileged Artix/KVM lab. Mounting and package changes happen in the guest."""

import argparse
from contextlib import contextmanager
import errno
import fcntl
import hashlib
import json
from math import comb
import os
from pathlib import Path
import re
import secrets
import selectors
import shutil
import struct
import statistics
import subprocess
import sys
import tarfile
import tempfile
import time
import wave

ROOT = Path(__file__).resolve().parent.parent
SOURCE_STATE = ROOT / "vm" / "state"
STATE = Path(os.environ.get("RYNIT_LAB_STATE", SOURCE_STATE)).expanduser()
BASE = STATE / "artix.base.qcow2"
SOURCE_BASE = SOURCE_STATE / "artix.base.qcow2"
IMAGE = STATE / "artix.rynit.qcow2"
VENDOR = SOURCE_STATE / "vendor" / "usr"
GUEST_BUILD_SOURCES = (
    "Cargo.toml",
    "Cargo.lock",
    "LICENSE",
    "crates",
    "services",
    "tests",
    "fuzz/Cargo.toml",
    "fuzz/Cargo.lock",
    "fuzz/README.md",
    "fuzz/fuzz_targets",
    # Include only the small compatibility fixtures in the guest build seed.
    "fuzz/corpus/reexec_handoff/minimal-v5-path-watch",
    "fuzz/corpus/reexec_handoff/minimal-v5-path-route",
    "fuzz/corpus/reexec_handoff/minimal-v6-socket-queue",
    "fuzz/corpus/reexec_handoff/minimal-v7-automount",
    "packaging",
)
GUEST_SOURCE_EXCLUDES = (
    "packaging/artifacts",
    "packaging/artix/artifacts",
)
RYNIT_PACKAGE_NAMES = {
    "rynit",
    "rynit-tools",
    "rynit-services",
    "rynit-compat",
    "rynit-migrate",
    "rynit-gaming",
    "rynit-artix",
}
CORE_RYNIT_PACKAGE_NAMES = {"rynit", "rynit-tools", "rynit-services"}
MANAGER_TEST_FILTERS = (
    "exec_reload_reports_failure_and_enforces_the_service_deadline",
    "dependency_listing_includes_its_marker_within_the_byte_limit",
    "restart_budget_resets_after_a_stable_run",
)
ANSI = re.compile(rb"\x1b\[[0-?]*[ -/]*[@-~]")
TERMINAL_OSC = re.compile(rb"\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)")
FATAL = re.compile(r"Kernel panic - not syncing|RYNIT_(?:[A-Z0-9_]+_)?FAILED(?:\s|$)")
READY = re.compile(r"^(?:(\S+ login:)\s+)?RYNIT_READY target=(\S+) init_ms=(\d+) elapsed_ms=(\d+)(?=\s|$)")
PID1_DISPATCH_MARKER = re.compile(
    r"^RYNIT_COMPARE_PID1_READY manager=(rynit|dinit|s6|openrc|runit|systemd|busybox|sysvinit|shepherd|finit) boottime_ns=([1-9][0-9]*)$"
)
SHUTDOWN = re.compile(r"^RYNIT_SHUTDOWN_SYNCED forced=(true|false) root_read_only=(true|false)(?=\s|$)")
SHUTDOWN_MOUNTS = re.compile(r"^ managed_mounts_remaining=([0-9]{1,10})$")
SHUTDOWN_INTERRUPTED = re.compile(
    r"^(RYNIT_[A-Z_].*?)\[\s*[0-9]+\.[0-9]+\](?:\[\s*T\s*\d+\])?\s+.+$"
)
SHUTDOWN_MARKER = "RYNIT_SHUTDOWN_SYNCED"
KERNEL_POWEROFF = re.compile(r"\[\s*\d+\.\d+\](?:\[\s*T\s*\d+\])?\s+reboot: Power down$")
LOGIN_PROMPT = re.compile(r"\blogin:\s*$")
LOGIN_PROMPT_PREFIX = re.compile(r"\blogin:\s*")
DINIT_READY_LOGIN_PROMPT = re.compile(r"\blogin:\s*DINIT_RECOVERY_READY\s*$")
DESKTOP_RESOURCE = re.compile(r"^RYNIT_DESKTOP_RESOURCE role=([a-z][a-z0-9_-]*) pid=(\d+) rss_kib=(\d+) pss_kib=(\d+) threads=(\d+)$")
DESKTOP_REEXEC_SUCCESS = re.compile(
    rb"^RYNIT_DESKTOP_REEXEC_SUCCESS pid1_same=1 user_manager_same=1 dbus_same=1 "
    rb"labwc_same=1 pipewire_same=1 wireplumber_same=1 system_services_same=1 "
    rb"system_service_processes=(?:[3-9]|[1-9][0-9]+) dbus_system_same=1 "
    rb"elogind_same=1 udevd_same=1\r?$",
    re.MULTILINE,
)
REEXEC_SUCCESS = re.compile(
    r"^RYNIT_REEXEC_SUCCESS pid1=1 starttime_before=(\d+) starttime_after=(\d+) service_pid_before=(\d+) service_pid_after=(\d+) service_starttime_before=(\d+) service_starttime_after=(\d+) service_log_after_count=(\d+)$",
    re.MULTILINE,
)
REEXEC_FULL_RUN_PRESSURE = re.compile(
    r"^RYNIT_REEXEC_FULL_RUN_PRESSURE filled_bytes=(\d+) configured_limit_bytes=(\d+) enospc=1$",
    re.MULTILINE,
)
REEXEC_FULL_RUN_RECOVERED = re.compile(
    r"^RYNIT_REEXEC_FULL_RUN_RECOVERED filled_bytes=(\d+) configured_limit_bytes=(\d+) original_size_bytes=(\d+) restored_size_bytes=(\d+)$",
    re.MULTILINE,
)
REEXEC_FAILURE_RECOVERED = re.compile(
    r"^RYNIT_REEXEC_FAILURE_RECOVERED pid1_starttime_before=(\d+) pid1_starttime_after=(\d+) service_pid_before=(\d+) service_pid_after=(\d+) service_starttime_before=(\d+) service_starttime_after=(\d+) service_log_after_count=(\d+) refusal=1$",
    re.MULTILINE,
)
REEXEC_ROLLBACK_RECOVERED = re.compile(
    r"^RYNIT_REEXEC_ROLLBACK_RECOVERED pid1_starttime_before=(\d+) pid1_starttime_after=(\d+) service_pid_before=(\d+) service_pid_after=(\d+) service_starttime_before=(\d+) service_starttime_after=(\d+) service_log_after_count=(\d+) rollback=1$",
    re.MULTILINE,
)
REEXEC_ROLLBACK_STATE = re.compile(
    r"^RYNIT_REEXEC_ROLLBACK_STATE service_active=1 main_pid_same=1 restarts_zero=1 target_active=1 start_hooks_once=1 manager_responsive=1$",
    re.MULTILINE,
)
REEXEC_HANDOFF_FAULT_REJECTED = re.compile(
    r"^RYNIT_REEXEC_HANDOFF_FAULT_REJECTED fault=(manifest|version) refusal=1$",
    re.MULTILINE,
)
REEXEC_ZRAM_SUCCESS = re.compile(
    rb"^RYNIT_REEXEC_ZRAM_SUCCESS pid1_same=1 service_same=1 device_same=1 swap_active=1 target_active=1 restarts_same=1\r?$",
    re.MULTILINE,
)
REEXEC_ZRAM_PAGEOUT_SUCCESS = re.compile(
    rb"^RYNIT_REEXEC_ZRAM_PAGEOUT_SUCCESS verified=1\r?$",
    re.MULTILINE,
)
REEXEC_ZRAM_PAGEOUT = re.compile(
    rb"^(?:[^\r\n]*\blogin: )?RYNIT_ZRAM_PAGEOUT swapped_kib=([1-9][0-9]*) verified_bytes=16777216\r?$",
    re.MULTILINE,
)
REEXEC_SWAPFILE_SUCCESS = re.compile(
    rb"^RYNIT_REEXEC_SWAPFILE_SUCCESS pid1_same=1 service_same=1 file_same=1 swap_active=1 target_active=1 restarts_same=1\r?$",
    re.MULTILINE,
)
REEXEC_SWAPFILE_PAGEOUT_SUCCESS = re.compile(
    rb"^RYNIT_REEXEC_SWAPFILE_PAGEOUT_SUCCESS verified=1\r?$",
    re.MULTILINE,
)
REEXEC_SWAPFILE_PAGEOUT = re.compile(
    rb"^(?:[^\r\n]*\blogin: )?RYNIT_SWAPFILE_PAGEOUT swapped_kib=([1-9][0-9]*) verified_bytes=16777216\r?$",
    re.MULTILINE,
)
REEXEC_CHILD_EXIT_RECOVERED = re.compile(
    r"^RYNIT_REEXEC_CHILD_EXIT_RECOVERED pid1_same=1 unit_failed=1 main_pid_zero=1 target_failed=1 target_active=0 process_gone=1 service_group_empty=1 restarts_zero=1 log_before_count=1 log_after_count=0 manager_responsive=1 refusal=1$",
    re.MULTILINE,
)
REEXEC_MULTI_SUCCESS = re.compile(
    r"^RYNIT_REEXEC_MULTI_SUCCESS simple_pid_before=(\d+) simple_pid_after=(\d+) simple_starttime_before=(\d+) simple_starttime_after=(\d+) simple_log_after_count=(\d+)$",
    re.MULTILINE,
)


def parse_pid1_dispatch_marker(line):
    """Parse the unique guest PID 1 dispatch marker echoed on ttyS0."""
    match = PID1_DISPATCH_MARKER.fullmatch(line)
    if match is None:
        return None
    return {"manager": match.group(1), "boottime_ns": int(match.group(2))}


REEXEC_NOTIFY_SUCCESS = re.compile(
    r"^RYNIT_REEXEC_NOTIFY_SUCCESS notify_pid_before=(\d+) notify_pid_after=(\d+) notify_starttime_before=(\d+) notify_starttime_after=(\d+) notify_service_log_after_count=(\d+) notify_event_after_count=(\d+) notify_watchdog_expired=(\d+)$",
    re.MULTILINE,
)
REEXEC_FORKING_SUCCESS = re.compile(
    r"^RYNIT_REEXEC_FORKING_SUCCESS forking_pid_before=(\d+) forking_pid_after=(\d+) forking_starttime_before=(\d+) forking_starttime_after=(\d+)$",
    re.MULTILINE,
)
REEXEC_TIMER_SUCCESS = re.compile(
    r"^RYNIT_REEXEC_TIMER_SUCCESS timer_remaining_before_ms=(\d+) timer_remaining_after_ms=(\d+) handoff_elapsed_ms=(\d+) timer_fired=(\d+)$",
    re.MULTILINE,
)
REEXEC_CALENDAR_SUCCESS = re.compile(
    r"^RYNIT_REEXEC_CALENDAR_SUCCESS before_ms=(\d+) after_ms=(\d+) elapsed_ms=(\d+) stamp_before=(\d+) stamp_after=(\d+) fired=(\d+)$",
    re.MULTILINE,
)
REEXEC_PATH_SUCCESS = re.compile(
    r"^RYNIT_REEXEC_PATH_SUCCESS pid1_same=(\d+) exists=(\d+) modified=(\d+) glob=(\d+) directory=(\d+)$",
    re.MULTILINE,
)
REEXEC_SOCKET_SUCCESS = re.compile(
    r"^RYNIT_REEXEC_SOCKET_SUCCESS pid1_same=(\d+) listener_reply=(\d+) accepted_queue=(\d+) datagram_reply=(\d+)$",
    re.MULTILINE,
)
REEXEC_AUTOMOUNT_SUCCESS = re.compile(
    r"^RYNIT_REEXEC_AUTOMOUNT_SUCCESS pid1_same=(\d+) restored=(\d+) activated=(\d+)$",
    re.MULTILINE,
)
REEXEC_MOUNT_SUCCESS = re.compile(
    r"^RYNIT_REEXEC_MOUNT_SUCCESS pid1_same=(\d+) restored=(\d+) identity_same=(\d+) data_same=(\d+) stopped=(\d+)$",
    re.MULTILINE,
)
REEXEC_ACTIVE_AUTOMOUNT_SUCCESS = re.compile(
    r"^RYNIT_REEXEC_AUTOMOUNT_ACTIVE_SUCCESS pid1_same=(\d+) automount_id_same=(\d+) backing_id_same=(\d+) data_same=(\d+) expiry_restored=(\d+) reactivated=(\d+)$",
    re.MULTILINE,
)
REEXEC_AUTOMOUNT_REFUSAL_SUCCESS = re.compile(
    r"^RYNIT_REEXEC_AUTOMOUNT_REFUSAL_SUCCESS pid1_same=1 service_same=1 attach_refused=1 "
    r"manager_responsive=1 mount_completed=1 stable_reexec=1 expiry_refused=1 "
    r"expiry_completed=1 reactivated=1$",
    re.MULTILINE,
)
INTERACTIVE_USER = "ryninteractive"


def clean_terminal(data):
    """Remove CSI and OSC terminal metadata before parsing serial markers."""
    return ANSI.sub(b"", TERMINAL_OSC.sub(b"", data))


def extract_json_document(value):
    """Extract the first JSON object from a serial marker payload.

    A serial login banner can share the marker line with the JSON report, and
    further console output can follow it before the closing marker. Find the
    first complete object and discard text on either side.
    """
    source = value.lstrip()
    decoder = json.JSONDecoder()
    offset = 0
    while (start := source.find("{", offset)) >= 0:
        try:
            document, end = decoder.raw_decode(source, start)
        except json.JSONDecodeError:
            offset = start + 1
            continue
        if isinstance(document, dict):
            return source[start:end]
        offset = start + 1
    raise ValueError("the marked JSON report was malformed")


class SerialLogin:
    def __init__(self, password, *, desktop=False, supervisor="rynit"):
        if supervisor not in ("rynit", "dinit", "openrc", "s6", "runit", "systemd"):
            raise ValueError("interactive login supports Rynit, Dinit, OpenRC, s6, runit, or systemd as the system supervisor")
        self.password = password
        self.desktop = desktop
        self.supervisor = supervisor
        self.phase = "boot"
        self.prompt_seen = False
        self.boot_ready = False

    def reply(self, line, elapsed_ms, timestamps, *, complete=True):
        readiness = READY.match(line) if complete else None
        dinit_ready = self.supervisor == "dinit" and complete and "DINIT_RECOVERY_READY" in line
        openrc_ready = self.supervisor == "openrc" and complete and "RYNIT_OPENRC_DESKTOP_SYSTEM_READY" in line
        s6_ready = self.supervisor == "s6" and complete and "RYNIT_S6_DESKTOP_SYSTEM_READY" in line
        runit_ready = self.supervisor == "runit" and complete and "RYNIT_RUNIT_DESKTOP_SYSTEM_READY" in line
        systemd_ready = self.supervisor == "systemd" and complete and "RYNIT_SYSTEMD_DESKTOP_SYSTEM_READY" in line
        login_prompt = bool(
            LOGIN_PROMPT.search(line)
            or (readiness and readiness[1])
            or (self.supervisor == "dinit" and DINIT_READY_LOGIN_PROMPT.search(line))
            or ((openrc_ready or s6_ready or runit_ready or systemd_ready) and LOGIN_PROMPT_PREFIX.search(line))
        )
        if self.phase == "boot":
            self.prompt_seen |= bool(login_prompt)
            if self.supervisor == "dinit":
                self.boot_ready |= dinit_ready
                if dinit_ready:
                    timestamps.setdefault("dinit_ready_ms", elapsed_ms)
            elif self.supervisor == "openrc":
                self.boot_ready |= openrc_ready
                if openrc_ready:
                    timestamps.setdefault("openrc_ready_ms", elapsed_ms)
            elif self.supervisor == "s6":
                self.boot_ready |= s6_ready
                if s6_ready:
                    timestamps.setdefault("s6_ready_ms", elapsed_ms)
            elif self.supervisor == "runit":
                self.boot_ready |= runit_ready
                if runit_ready:
                    timestamps.setdefault("runit_ready_ms", elapsed_ms)
            elif self.supervisor == "systemd":
                self.boot_ready |= systemd_ready
                if systemd_ready:
                    timestamps.setdefault("systemd_ready_ms", elapsed_ms)
            else:
                self.boot_ready |= bool(
                    readiness
                    and readiness[2] in ("interactive-lab.target", "reexec-desktop-lab.target")
                )
            if self.prompt_seen and self.boot_ready:
                self.phase = "wrong-password"
                return INTERACTIVE_USER + "\r"
        elif self.phase == "wrong-password" and line.endswith("Password:"):
            self.phase = "await-denial"
            return "wrong-" + self.password + "\r"
        elif self.phase == "await-denial" and complete and line == "Login incorrect":
            self.phase = "retry-login"
            timestamps["interactive_denied_ms"] = elapsed_ms
        elif self.phase == "retry-login" and login_prompt:
            self.phase = "password"
            return INTERACTIVE_USER + "\r"
        elif self.phase == "password" and line.endswith("Password:"):
            self.phase = "await-shell"
            return self.password + "\r"
        elif self.phase == "await-shell" and complete and re.fullmatch(r"RYNIT_INTERACTIVE_AUTHENTICATED uid=[1-9]\d* session=\S+", line):
            timestamps["interactive_authenticated_ms"] = elapsed_ms
            if self.desktop:
                self.phase = "await-desktop"
                return "/usr/bin/dbus-run-session -- /usr/lib/rynit/guest-desktop-session\r"
            self.phase = "await-command"
            return "printf '%s%s\\n' RYNIT_INTERACTIVE_COMMAND_ COMPLETE\r"
        elif self.phase == "await-desktop" and complete and line == "RYNIT_DESKTOP_READY":
            timestamps.setdefault("desktop_ready_ms", elapsed_ms)
        elif self.phase == "await-desktop" and complete and line == "RYNIT_DESKTOP_SHUTDOWN_BEGIN":
            timestamps.setdefault("desktop_shutdown_begin_ms", elapsed_ms)
        elif self.phase == "await-desktop" and complete and line == "RYNIT_DESKTOP_TEST_COMPLETE" and "desktop_ready_ms" in timestamps:
            timestamps["desktop_shutdown_ms"] = elapsed_ms
            self.phase = "await-command"
            return "printf '%s%s\\n' RYNIT_INTERACTIVE_COMMAND_ COMPLETE\r"
        elif self.phase == "await-command" and complete and line == "RYNIT_INTERACTIVE_COMMAND_COMPLETE":
            self.phase = "await-logout"
            timestamps["interactive_command_ms"] = elapsed_ms
            return "exit\r"
        elif self.phase == "await-logout" and login_prompt:
            self.phase = "complete"
            timestamps["interactive_logout_ms"] = elapsed_ms
        return None


def shutdown_record(line, report, interrupted):
    # The kernel's console message can cut a userspace record at any field.
    # Match the original line for the kernel event before reconstructing here.
    stripped = line.lstrip()
    if not stripped:
        # A serial read can end between the CR and LF of the same line.
        return False, interrupted
    if interrupted is not None and not stripped.startswith("RYNIT_"):
        line = interrupted + line
    line = line.strip()
    if not line.startswith(SHUTDOWN_MARKER):
        marker_start = line.find(SHUTDOWN_MARKER)
        if marker_start > 0 and "RYNIT_SHUTDOWN_BEGIN".startswith(line[:marker_start]):
            # PID 1 can print the begin and synced records concurrently to the
            # same serial console; retain only the complete synced record when
            # their writes interleave at the byte boundary.
            line = line[marker_start:]
    if fragment := SHUTDOWN_INTERRUPTED.fullmatch(line):
        prefix = fragment[1]
        if not (prefix.startswith(SHUTDOWN_MARKER) or SHUTDOWN_MARKER.startswith(prefix)):
            return False, None
        # A partial count must wait for its continuation.
        if match := SHUTDOWN.match(prefix):
            forced, readonly = match.groups()
            report.update(shutdown_forced=forced == "true", shutdown_root_read_only=readonly == "true")
            return True, prefix
        return False, prefix
    match = SHUTDOWN.match(line)
    if not match:
        return False, None
    forced, readonly = match.groups()
    report.update(shutdown_forced=forced == "true", shutdown_root_read_only=readonly == "true")
    if count := SHUTDOWN_MOUNTS.fullmatch(line[match.end():]):
        report["managed_mounts_remaining"] = int(count[1])
    return True, None


def shutdown_at_eof(buffer, interrupted):
    # The kernel can power off after the final zero but before the line ends.
    # The formatter does not pad the count, so a zero proves the entire value.
    recovered = {}
    tail = clean_terminal(buffer).decode(errors="replace")
    shutdown_record(tail, recovered, interrupted)
    return recovered if recovered.get("managed_mounts_remaining") == 0 else {}


def require_vm_state_storage():
    """Keep VM images and caches on the same filesystem as the Games2 workspace."""
    source = SOURCE_STATE.resolve(strict=True)
    state = STATE.resolve()
    probe = state
    while not probe.exists():
        if probe.parent == probe:
            raise RuntimeError(f"cannot locate storage for VM state: {state}")
        probe = probe.parent
    if probe.stat().st_dev != source.stat().st_dev:
        raise RuntimeError(
            f"VM state must stay on Games2 with the project: {state}"
        )
    return state


def require_vm_storage_path(path, purpose="VM data"):
    """Reject VM build, cache, and scratch paths that resolve off Games2."""
    source = SOURCE_STATE.resolve(strict=True)
    destination = Path(path).expanduser().resolve()
    probe = destination
    while not probe.exists():
        if probe.parent == probe:
            raise RuntimeError(f"cannot locate storage for {purpose}: {destination}")
        probe = probe.parent
    if probe.stat().st_dev != source.stat().st_dev:
        raise RuntimeError(f"{purpose} must stay on Games2: {destination}")
    return destination


def require_qemu_image_chain(path, purpose="VM disk image"):
    """Require every QCOW2 backing layer to resolve to the Games2 filesystem."""
    image = require_vm_storage_path(path, purpose)
    try:
        result = run(
            ["qemu-img", "info", "--backing-chain", "--output=json", str(image)],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
    except subprocess.CalledProcessError as error:
        detail = (error.stderr or "").strip().replace("\n", " ")[:400]
        suffix = f": {detail}" if detail else ""
        raise RuntimeError(f"cannot inspect {purpose} backing chain: {image}{suffix}") from error
    try:
        chain = json.loads(result.stdout)
    except (json.JSONDecodeError, TypeError) as error:
        raise RuntimeError(f"cannot parse {purpose} backing chain: {image}") from error
    if not isinstance(chain, list) or not chain:
        raise RuntimeError(f"invalid {purpose} backing chain: {image}")

    parent = ROOT
    for index, layer in enumerate(chain):
        filename = layer.get("filename") if isinstance(layer, dict) else None
        if not isinstance(filename, str) or not filename:
            raise RuntimeError(f"invalid {purpose} backing layer: {image}")
        candidate = Path(filename)
        if not candidate.is_absolute():
            candidate = (image.parent if index == 0 else parent) / candidate
        candidate = require_vm_storage_path(candidate, f"{purpose} backing layer")
        specific = layer.get("format-specific")
        data = specific.get("data") if isinstance(specific, dict) else None
        if isinstance(data, dict) and "data-file" in data:
            data_file = data["data-file"]
            if not isinstance(data_file, str) or not data_file:
                raise RuntimeError(f"invalid {purpose} external data file: {candidate}")
            data_path = Path(data_file)
            if not data_path.is_absolute():
                data_path = candidate.parent / data_path
            require_vm_storage_path(data_path, f"{purpose} external data file")
        parent = candidate.parent
    if chain[0]["filename"] != str(image):
        raise RuntimeError(f"qemu-img inspected a different {purpose}: {image}")
    return image


def validate_legacy_vm_cache():
    """Reject the historical home-directory cache unless it resolves to Games2."""
    legacy = Path.home() / ".cache" / "rynit-vm"
    if os.path.lexists(legacy):
        return require_vm_storage_path(legacy, "legacy VM cache")
    return None


def vm_temp_dir():
    """Return the private, Games2-backed temporary directory for VM tools."""
    state = require_vm_state_storage()
    temporary = state / "tmp"
    temporary.mkdir(mode=0o700, parents=True, exist_ok=True)
    info = temporary.lstat()
    if (not temporary.is_dir() or info.st_uid != os.getuid()
            or info.st_mode & 0o077
            or info.st_dev != SOURCE_STATE.resolve(strict=True).stat().st_dev):
        raise PermissionError("VM temporary directory must be private and stored on Games2")
    return temporary


def env():
    result = os.environ.copy()
    state = require_vm_state_storage()
    validate_legacy_vm_cache()
    temporary = vm_temp_dir()
    cache = state / "cache"
    cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    cache_info = cache.lstat()
    if (not cache.is_dir() or cache_info.st_uid != os.getuid()
            or cache_info.st_mode & 0o077
            or cache_info.st_dev != SOURCE_STATE.resolve(strict=True).stat().st_dev):
        raise PermissionError("VM cache directory must be private and stored on Games2")
    result["TMPDIR"] = str(temporary)
    result["XDG_CACHE_HOME"] = str(cache)
    result["CARGO_HOME"] = str(require_vm_storage_path(
        result.get("CARGO_HOME", state / "cargo-home"), "VM Cargo cache"
    ))
    result["CARGO_TARGET_DIR"] = str(require_vm_storage_path(
        result.get("CARGO_TARGET_DIR", state / "target"), "VM build cache"
    ))
    if (VENDOR / "bin" / "qemu-system-x86_64").exists():
        result["PATH"] = f"{VENDOR / 'bin'}:{result.get('PATH', '')}"
        result["LD_LIBRARY_PATH"] = f"{VENDOR / 'lib'}:{result.get('LD_LIBRARY_PATH', '')}".rstrip(":")
        result["QEMU_MODULE_DIR"] = str(VENDOR / "lib" / "qemu")
    return result


def is_state_child(path):
    """Accept one-level artifacts in either the configured or source VM state."""
    try:
        parent = Path(path).resolve().parent
        return parent in {require_vm_state_storage(), SOURCE_STATE.resolve()}
    except (OSError, RuntimeError):
        return False


def sha256_file(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def report_path(path):
    """Keep workspace artifacts relative and report external lab-state paths directly."""
    resolved = Path(path).resolve()
    try:
        return str(resolved.relative_to(ROOT.resolve()))
    except ValueError:
        return str(resolved)


def run(args, **kwargs):
    return subprocess.run(args, cwd=ROOT, env=env(), check=True, **kwargs)


def cargo_target():
    metadata = run(["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"],
                   stdout=subprocess.PIPE)
    return Path(json.loads(metadata.stdout)["target_directory"])


def qemu(disk, memory, cpus, *, seed=None, snapshot=False):
    if seed is not None:
        seed = require_vm_storage_path(seed, "VM seed image")
    disk = require_qemu_image_chain(disk, "VM disk image")
    disk_cache = os.environ.get("RYNIT_LAB_DISK_CACHE", "none")
    if disk_cache not in {"none", "writeback", "writethrough", "directsync"}:
        raise ValueError("RYNIT_LAB_DISK_CACHE must be none, writeback, writethrough or directsync")
    accelerator = os.environ.get("RYNIT_LAB_ACCEL", "kvm")
    if accelerator == "kvm":
        machine = ["-machine", "q35,accel=kvm", "-cpu", "host"]
    elif accelerator == "tcg":
        machine = ["-machine", "q35", "-accel", "tcg,thread=multi", "-cpu", "max"]
    else:
        raise ValueError("RYNIT_LAB_ACCEL must be kvm or tcg")
    args = ["qemu-system-x86_64"]
    if (VENDOR / "share" / "qemu").exists():
        args += ["-L", str(VENDOR / "share" / "qemu")]
    args += machine + ["-smp", str(cpus),
             "-m", str(memory), "-display", "none", "-monitor", "none", "-serial", "stdio",
             "-no-reboot", "-smbios", "type=1,manufacturer=RynitLab,product=RynitLab",
             "-drive", f"if=virtio,format=qcow2,file={disk},cache={disk_cache},discard=unmap" + (",snapshot=on" if snapshot else ""),
             "-netdev", "user,id=n", "-device", "virtio-net-pci,netdev=n"]
    if seed:
        args += ["-drive", f"if=virtio,format=raw,file={seed},readonly=on"]
    return args


def validate_qemu_acceleration(args):
    """Fail early when a QEMU command requests KVM the caller cannot open."""
    if not args or not Path(os.fsdecode(args[0])).name.startswith("qemu-system-"):
        return

    kvm_requested = False
    index = 1
    while index < len(args):
        option = os.fsdecode(args[index])
        if option == "-machine" and index + 1 < len(args):
            settings = os.fsdecode(args[index + 1]).split(",")
            kvm_requested |= any(setting == "accel=kvm" for setting in settings)
            index += 2
            continue
        if option == "-accel" and index + 1 < len(args):
            accelerator = os.fsdecode(args[index + 1]).split(",", 1)[0]
            kvm_requested |= accelerator == "kvm"
            index += 2
            continue
        index += 1

    if kvm_requested and not os.access("/dev/kvm", os.R_OK | os.W_OK):
        raise RuntimeError(
            "QEMU KVM acceleration was requested, but /dev/kvm is not readable and "
            "writable by this account. Set RYNIT_LAB_ACCEL=tcg for functional "
            "diagnostics only; TCG timing is not valid for competitive benchmarks."
        )


def validate_qemu_arguments(args):
    """Validate KVM access and keep every QEMU file on the Games2 filesystem."""
    if not args or not Path(os.fsdecode(args[0])).name.startswith("qemu-system-"):
        return
    validate_qemu_acceleration(args)

    index = 1
    while index < len(args):
        option = os.fsdecode(args[index])
        if option == "-drive":
            if index + 1 >= len(args):
                raise ValueError("QEMU -drive is missing its options")
            specification = os.fsdecode(args[index + 1])
            fields = specification.split(",")
            files = [field[5:] for field in fields if field.startswith("file=")]
            if len(files) > 1 or (files and not files[0]):
                raise ValueError("QEMU drive has an invalid file option")
            if files:
                path = Path(files[0]).expanduser()
                if not path.is_absolute():
                    path = ROOT / path
                formats = [field[7:] for field in fields if field.startswith("format=")]
                if len(formats) > 1:
                    raise ValueError("QEMU drive has duplicate format options")
                if formats == ["raw"]:
                    require_vm_storage_path(path, "QEMU drive file")
                else:
                    require_qemu_image_chain(path, "QEMU drive image")
            index += 2
            continue

        if option in {"-kernel", "-initrd", "-bios", "-L"}:
            if index + 1 >= len(args):
                raise ValueError(f"QEMU {option} is missing its path")
            path = Path(os.fsdecode(args[index + 1])).expanduser()
            if not path.is_absolute():
                path = ROOT / path
            require_vm_storage_path(path, f"QEMU {option} path")
            index += 2
            continue
        index += 1


def boot_files(image):
    directory = STATE / "installed" / Path(image).name
    return directory / "vmlinuz", directory / "initramfs"


def scratch_storage(minimum_free=9 * 1024**3, *, candidates=None):
    """Choose VM staging storage on Games2 only, and only with enough free space."""
    state = require_vm_state_storage()
    if candidates is None:
        configured = os.environ.get("RYNIT_LAB_SCRATCH")
        locations = (Path(configured).expanduser(),) if configured else (state,)
    else:
        configured = None
        locations = candidates
    for candidate in locations:
        candidate = Path(candidate).expanduser()
        if not candidate.is_dir():
            continue
        try:
            candidate = require_vm_storage_path(candidate, "VM staging")
        except RuntimeError:
            if configured:
                raise
            continue
        if shutil.disk_usage(candidate).free >= minimum_free:
            return candidate
    raise RuntimeError(
        f"VM staging needs at least {minimum_free / 1024**3:.1f} GiB free; "
        f"checked Games2 locations only: {', '.join(map(str, locations))}"
    )


def benchmark_runs_root():
    """Create and return the benchmark output root only on the Games2 volume."""
    configured = os.environ.get("RYNIT_BENCHMARK_RUNS")
    requested = Path(configured).expanduser() if configured else ROOT / "benchmarks" / "runs"
    root = require_vm_storage_path(requested, "VM benchmark output")
    root.mkdir(parents=True, exist_ok=True)
    return require_vm_storage_path(root, "VM benchmark output")


@contextmanager
def guest_test_artifacts(prefix):
    """Remove successful test overlays and retain failed ones for diagnosis."""
    directory = Path(tempfile.mkdtemp(prefix=prefix, dir=STATE))
    try:
        yield directory
    except BaseException:
        print(f"Preserving failed guest artifacts at {directory}", file=sys.stderr)
        raise
    else:
        shutil.rmtree(directory)


def provisioned_service_timeout(name, requested):
    minimum = {"endurance": 900, "gaming": 300, "gamemode": 300,
               "fish-completions": 300, "luks": 1800}.get(name, requested)
    return max(requested, minimum)


def verify_gaming_frame_samples(console, expected_pair_count=30):
    rows = []
    for line in console.splitlines():
        if not line.startswith("RYNIT_GAMING_FRAME_SAMPLE "):
            continue
        row = json.loads(line.removeprefix("RYNIT_GAMING_FRAME_SAMPLE "))
        if (not isinstance(row.get("pair"), int)
                or row.get("profile") not in ("balanced", "performance")
                or not all(isinstance(row.get(key), int) and row[key] > 0
                           for key in ("p50_ns", "p95_ns", "p99_ns", "checksum"))):
            raise ValueError("gaming frame sample contains invalid fields")
        rows.append(row)
    expected_pairs = set(range(1, expected_pair_count + 1))
    by_pair = {}
    for row in rows:
        if row["pair"] not in expected_pairs:
            raise ValueError("gaming frame sample has an unexpected pair number")
        if row["profile"] in by_pair.setdefault(row["pair"], {}):
            raise ValueError("gaming frame sample duplicated a profile")
        by_pair[row["pair"]][row["profile"]] = row
    if set(by_pair) != expected_pairs or any(
        set(pair) != {"balanced", "performance"} for pair in by_pair.values()
    ):
        raise ValueError(
            f"gaming frame benchmark did not complete all {expected_pair_count} pairs"
        )
    def summarize(values):
        ordered = sorted(values)
        tail = 0
        interval = None
        outcomes = 2 ** len(ordered)
        for index in range(len(ordered) // 2):
            from math import comb

            tail += comb(len(ordered), index)
            if 40 * tail > outcomes:
                break
            interval = [ordered[index], ordered[-index - 1]]
        return {
            "n": len(ordered),
            "median": statistics.median(ordered),
            "mean": statistics.mean(ordered),
            "minimum": ordered[0],
            "maximum": ordered[-1],
            "sample_standard_deviation": statistics.stdev(ordered),
            "p95_nearest_rank": ordered[(95 * len(ordered) + 99) // 100 - 1],
            "median_rank_interval_95": interval,
        }

    metrics = ("p50_ns", "p95_ns", "p99_ns")
    paired = {
        metric: summarize([
            by_pair[pair]["performance"][metric] - by_pair[pair]["balanced"][metric]
            for pair in sorted(by_pair)
        ])
        for metric in metrics
    }
    differences = [
        by_pair[pair]["performance"]["p99_ns"] - by_pair[pair]["balanced"]["p99_ns"]
        for pair in sorted(by_pair)
    ]
    return {
        "gaming_frame_benchmark_scope": "synthetic CPU frame work under sibling cgroup load; not game FPS",
        "gaming_frame_pairs": len(differences),
        "gaming_frame_profile_medians": {
            profile: {metric: statistics.median(
                by_pair[pair][profile][metric] for pair in sorted(by_pair)
            ) for metric in metrics}
            for profile in ("balanced", "performance")
        },
        "gaming_frame_performance_minus_balanced": paired,
        "performance_minus_balanced_p99_median_ns": paired["p99_ns"]["median"],
        "performance_p99_lower_pairs": sum(value < 0 for value in differences),
        "performance_p99_equal_pairs": sum(value == 0 for value in differences),
        "performance_p99_higher_pairs": sum(value > 0 for value in differences),
        "gaming_frame_samples": rows,
    }


def update_gaming_report(log, report):
    """Persist the validated CPU-only gaming workload analysis with its VM report."""
    console = log.read_text(errors="replace")
    mode = re.search(
        r"^RYNIT_GAMING_FRAME_MODE type=([a-z-]+) pairs=([0-9]+) samples=([0-9]+)$",
        console,
        re.MULTILINE,
    )
    mode_name, expected_pairs = ("kvm-benchmark", 30)
    if mode is not None:
        mode_name, expected_pairs = mode.group(1), int(mode.group(2))
    if mode_name == "tcg-functional" and "RYNIT_GAMING_FRAME_TEST_SKIPPED reason=tcg-performance-not-representative" in console:
        report["gaming_frame_execution_mode"] = mode_name
        report["gaming_frame_benchmark_skipped"] = "TCG performance sampling is not representative"
        log.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
        return
    report.update(verify_gaming_frame_samples(console, expected_pairs))
    report["gaming_frame_execution_mode"] = mode_name
    if mode_name == "tcg-functional":
        report["gaming_frame_benchmark_scope"] += (
            "; TCG diagnostic sample count, not performance-comparable"
        )
    log.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")


def copy_sparse(source, destination):
    """Copy allocated qcow2 extents without materializing its virtual size."""
    source_fd = os.open(source, os.O_RDONLY | os.O_CLOEXEC)
    try:
        destination_fd = os.open(
            destination, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_CLOEXEC, 0o644
        )
    except BaseException:
        os.close(source_fd)
        raise
    try:
        size = os.fstat(source_fd).st_size
        os.ftruncate(destination_fd, size)
        offset = 0
        while offset < size:
            try:
                data = os.lseek(source_fd, offset, os.SEEK_DATA)
            except OSError as error:
                if error.errno == errno.ENXIO:
                    break
                if error.errno not in (errno.EINVAL, errno.ENOTSUP):
                    raise
                data = offset
            try:
                hole = os.lseek(source_fd, data, os.SEEK_HOLE)
            except OSError as error:
                if error.errno not in (errno.EINVAL, errno.ENOTSUP):
                    raise
                hole = size
            cursor = data
            while cursor < hole:
                amount = min(hole - cursor, 8 * 1024 * 1024)
                try:
                    copied = os.copy_file_range(
                        source_fd, destination_fd, amount, cursor, cursor
                    )
                except OSError as error:
                    if error.errno not in (errno.EXDEV, errno.EINVAL, errno.ENOSYS, errno.ENOTSUP):
                        raise
                    block = os.pread(source_fd, amount, cursor)
                    if not block:
                        raise OSError(errno.EIO, "short read while copying VM image")
                    copied = os.pwrite(destination_fd, block, cursor) if any(block) else len(block)
                if copied <= 0:
                    raise OSError(errno.EIO, "short copy while publishing VM image")
                cursor += copied
            offset = max(hole, offset + 1)
        os.fsync(destination_fd)
    except BaseException:
        os.close(destination_fd)
        os.close(source_fd)
        Path(destination).unlink(missing_ok=True)
        raise
    else:
        os.close(destination_fd)
        os.close(source_fd)


def copy_file_atomic(source, destination):
    """Publish a small artifact atomically on its destination filesystem."""
    destination = Path(destination)
    destination.parent.mkdir(parents=True, exist_ok=True)
    staged = destination.with_name(f".{destination.name}.{os.getpid()}.partial")
    try:
        shutil.copy2(source, staged)
        with staged.open("rb") as artifact:
            os.fsync(artifact.fileno())
        os.replace(staged, destination)
        directory_fd = os.open(
            destination.parent, os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC
        )
        try:
            os.fsync(directory_fd)
        finally:
            os.close(directory_fd)
    except BaseException:
        staged.unlink(missing_ok=True)
        raise


def ensure_boot_files(image):
    artifacts = boot_files(image)
    if all(path.is_file() for path in artifacts):
        return artifacts

    # A scratch lab state can reuse the boot artifacts already extracted for
    # an image that lives in the persistent source state. Restrict this
    # fallback to that exact source-state path; an external image with the
    # same basename may contain a different kernel and must be inspected.
    source_image = Path(image).resolve()
    if source_image.parent == SOURCE_STATE.resolve():
        source_artifacts = tuple(
            SOURCE_STATE / "installed" / source_image.name / name
            for name in ("vmlinuz", "initramfs")
        )
        if all(path.is_file() for path in source_artifacts):
            return source_artifacts

    extract_kernel(image)
    return boot_files(image)


def guest_kernel(args, init, extra="", *, image=SOURCE_BASE, root_label="RYNIT_ARTIX"):
    kernel, initramfs = ensure_boot_files(image)
    return args + ["-kernel", str(kernel), "-initrd", str(initramfs),
                   "-append", f"root=LABEL={root_label} rw console=ttyS0,115200n8 panic=1 {init} {extra}".strip()]


def supervise(args, log, timeout, *, inject=None, select_dinit=False, success=None, stop_at=None, echo=False,
              serial_login=None, after_login=None, on_start=None, ignore_fatal=False, success_reply=None,
              success_reply_delay=0):
    validate_qemu_arguments(args)
    started = time.monotonic_ns()
    timestamps = {}
    buffer = b""
    injected = False
    replied_to_success = False
    menu_bytes = b""
    error = None
    report = {}
    shutdown_interrupted = None

    def maybe_after_login():
        nonlocal after_login, error
        if after_login is None or error or "console_login_ms" not in timestamps:
            return
        try:
            completed = after_login()
        except OSError as failure:
            error = f"could not send the guest poweroff request: {failure}"
        else:
            if completed is not False:
                after_login = None

    def success_marker_matches(line):
        if callable(success):
            return success(line)
        if line == success:
            return True
        prompt = LOGIN_PROMPT_PREFIX.search(line)
        return bool(prompt and line[prompt.end():] == success)

    def record_success(line, elapsed_ms):
        nonlocal replied_to_success
        if not success or not success_marker_matches(line):
            return
        if not callable(success):
            prompt = LOGIN_PROMPT_PREFIX.search(line)
            if prompt and line[prompt.end():] == success:
                timestamps.setdefault("console_login_ms", elapsed_ms)
        timestamps.setdefault("success_ms", elapsed_ms)
        if success_reply is not None and not replied_to_success:
            if success_reply_delay > 0:
                time.sleep(success_reply_delay)
            child.stdin.write(success_reply.encode())
            child.stdin.flush()
            replied_to_success = True

    with log.open("wb") as trace, subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                                  stderr=subprocess.STDOUT, env=env(), cwd=ROOT) as child:
        assert child.stdout is not None and child.stdin is not None
        with selectors.DefaultSelector() as selector:
            selector.register(child.stdout, selectors.EVENT_READ)
            try:
                if on_start is not None:
                    try:
                        on_start(child)
                    except (OSError, ValueError, RuntimeError) as failure:
                        error = f"could not initialize QEMU: {failure}"
                while time.monotonic_ns() - started < timeout * 1_000_000_000:
                    if error:
                        break
                    if not selector.select(timeout=0.25):
                        if child.poll() is not None:
                            break
                        maybe_after_login()
                        if error:
                            break
                        if stop_at and stop_at(timestamps):
                            break
                        continue
                    data = os.read(child.stdout.fileno(), 65536)
                    if not data: break
                    trace.write(data)
                    trace.flush()
                    if echo:
                        sys.stdout.buffer.write(data)
                        sys.stdout.buffer.flush()
                    if select_dinit and not injected:
                        menu_bytes = (menu_bytes + data)[-8192:]
                        menu = ANSI.sub(b"", menu_bytes)
                        if b"Artix Linux (Dinit recovery)" in menu:
                            keys = b"\x1b[B\r" if b"Artix Linux (Rynit)" in menu else b"\r"
                            child.stdin.write(keys)
                            child.stdin.flush()
                            injected = True
                    buffer += data
                    rows = re.split(rb"[\r\n]+", buffer)
                    buffer = rows.pop()[-65536:]
                    for raw in rows:
                        console = clean_terminal(raw).decode(errors="replace")
                        line = console.strip()
                        elapsed_ms = (time.monotonic_ns() - started) / 1_000_000
                        pid1_dispatch = parse_pid1_dispatch_marker(line)
                        if pid1_dispatch is not None:
                            timestamps["pid1_dispatch_marker_count"] = (
                                timestamps.get("pid1_dispatch_marker_count", 0) + 1
                            )
                            timestamps.setdefault("pid1_dispatch_host_ms", elapsed_ms)
                            timestamps.setdefault(
                                "pid1_dispatch_manager", pid1_dispatch["manager"]
                            )
                            timestamps.setdefault(
                                "pid1_dispatch_guest_boottime_ns",
                                pid1_dispatch["boottime_ns"],
                            )
                        if inject and not injected and "no job control in this shell" in line:
                            child.stdin.write(inject.encode() + b"\n")
                            child.stdin.flush()
                            injected = True
                        if "ERROR: Root device mounted successfully, but /usr/bin/rynit does not exist." in line:
                            timestamps.setdefault("missing_rynit_init_ms", elapsed_ms)
                        if "Bailing out, you are on your own." in line:
                            timestamps.setdefault("initramfs_emergency_shell_ms", elapsed_ms)
                        if FATAL.search(line) and not ignore_fatal:
                            error = line
                            break
                        if (match := READY.match(line)):
                            login, target, init_ms, ready_ms = match.groups()
                            report.update(target=target, manager_init_ms=int(init_ms), target_ready_ms=int(ready_ms))
                            timestamps.setdefault("host_target_signal_ms", elapsed_ms)
                            if login:
                                timestamps.setdefault("console_login_ms", elapsed_ms)
                        if line.startswith("RYNIT_SHUTDOWN_BEGIN"):
                            timestamps.setdefault("shutdown_begin_ms", elapsed_ms)
                        if line == "RYNIT_COMPARE_SHUTDOWN_REQUEST":
                            timestamps.setdefault("poweroff_request_ms", elapsed_ms)
                        if KERNEL_POWEROFF.search(line):
                            timestamps.setdefault("kernel_poweroff_ms", elapsed_ms)
                        synced, shutdown_interrupted = shutdown_record(console, report, shutdown_interrupted)
                        if synced:
                            timestamps.setdefault("shutdown_synced_ms", elapsed_ms)
                        if LOGIN_PROMPT.search(line) or DINIT_READY_LOGIN_PROMPT.search(line):
                            timestamps.setdefault("console_login_ms", elapsed_ms)
                        record_success(line, elapsed_ms)
                        if serial_login and (reply := serial_login.reply(line, elapsed_ms, timestamps)):
                            child.stdin.write(reply.encode())
                            child.stdin.flush()
                    tail = clean_terminal(buffer).decode(errors="replace")
                    elapsed_ms = (time.monotonic_ns() - started) / 1_000_000
                    if LOGIN_PROMPT.search(tail) or DINIT_READY_LOGIN_PROMPT.search(tail):
                        timestamps.setdefault("console_login_ms", elapsed_ms)
                    if success and not callable(success):
                        record_success(tail.strip(), elapsed_ms)
                    if serial_login and not error and (reply := serial_login.reply(tail.strip(), elapsed_ms, timestamps, complete=False)):
                        child.stdin.write(reply.encode())
                        child.stdin.flush()
                    maybe_after_login()
                    if error or (stop_at and stop_at(timestamps)):
                        break
                else:
                    error = f"VM timed out after {timeout}s"
            finally:
                intentional_stop = stop_at is not None and stop_at(timestamps)
                if (error or intentional_stop) and child.poll() is None:
                    child.terminate()
                try:
                    child.wait(timeout=4)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()
                    error = error or "QEMU did not exit after serial EOF"
        if not error and child.returncode == 0 and shutdown_interrupted is not None and "kernel_poweroff_ms" in timestamps:
            recovered = shutdown_at_eof(buffer, shutdown_interrupted)
            if recovered:
                report.update(recovered)
                timestamps.setdefault("shutdown_synced_ms", timestamps["kernel_poweroff_ms"])
        report.update(timestamps)
        report["qemu_status"] = child.returncode
        if not error and not intentional_stop and child.returncode != 0:
            error = f"QEMU returned {child.returncode}"
        if not error and success and "success_ms" not in timestamps:
            marker = getattr(success, "__name__", success)
            error = f"missing guest marker {marker}"
    report["serial_log"] = report_path(log)
    report["error"] = error
    log.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
    if error:
        raise RuntimeError(f"{error}. See {log}")
    return report


def mkseed(inputs, populate):
    stage = inputs / "files"
    stage.mkdir()
    populate(stage)
    seed = inputs / "seed.ext4"
    size = sum(path.stat().st_size for path in stage.rglob("*") if path.is_file())
    with seed.open("wb") as file:
        file.truncate(max(32 * 1024 * 1024, size * 2))
    run(["mkfs.ext4", "-q", "-L", "RYNIT_SEED", "-d", str(stage), str(seed)])
    return seed


def prepare_iso(iso):
    if not iso.is_file():
        raise RuntimeError("provide a verified Artix Dinit ISO or run vm/fetch-iso.sh")
    label = subprocess.check_output(["blkid", "-p", "-s", "LABEL", "-o", "value", iso], text=True).strip()
    if not re.fullmatch(r"ARTIX_[A-Z0-9_-]+", label):
        raise RuntimeError(f"unexpected installation ISO label {label!r}")
    live = STATE / "live"
    live.mkdir(exist_ok=True)
    run(["bsdtar", "-xf", iso, "-C", live, "boot/vmlinuz-x86_64", "boot/initramfs-x86_64.img"])
    return label, live


def copy_root_partition(disk, partition):
    # The lab's partition starts at the 1 MiB boundary. Reflink its range
    # when the workspace filesystem supports it, avoiding a second disk copy.
    if hasattr(fcntl, "FICLONERANGE"):
        try:
            with disk.open("rb") as source, partition.open("wb") as target:
                size = os.fstat(source.fileno()).st_size
                offset = 1024 * 1024
                if size <= offset:
                    raise ValueError("guest disk is smaller than its partition-table offset")
                region = struct.pack("=qQQQ", source.fileno(), offset, size - offset, 0)
                fcntl.ioctl(target, fcntl.FICLONERANGE, region)
            return
        except OSError as error:
            if error.errno not in (errno.EOPNOTSUPP, errno.ENOTTY, errno.EINVAL, errno.EXDEV):
                raise
    # Keep this fallback independent of GNU dd: the lab may run in a small
    # recovery environment that only provides BusyBox applets. Preserve holes
    # where SEEK_DATA/SEEK_HOLE is supported, and stream the range otherwise.
    source_fd = os.open(disk, os.O_RDONLY | os.O_CLOEXEC)
    destination_fd = os.open(
        partition, os.O_WRONLY | os.O_CREAT | os.O_TRUNC | os.O_CLOEXEC, 0o644
    )
    try:
        size = os.fstat(source_fd).st_size
        offset = 1024 * 1024
        if size <= offset:
            raise ValueError("guest disk is smaller than its partition-table offset")
        os.ftruncate(destination_fd, size - offset)
        cursor = offset
        while cursor < size:
            try:
                data = os.lseek(source_fd, cursor, os.SEEK_DATA)
            except OSError as error:
                if error.errno == errno.ENXIO:
                    break
                if error.errno not in (errno.EINVAL, errno.ENOTSUP):
                    raise
                data = cursor
            try:
                hole = os.lseek(source_fd, data, os.SEEK_HOLE)
            except OSError as error:
                if error.errno not in (errno.EINVAL, errno.ENOTSUP):
                    raise
                hole = size
            copied_at = data
            while copied_at < hole:
                amount = min(hole - copied_at, 8 * 1024 * 1024)
                try:
                    copied = os.copy_file_range(
                        source_fd, destination_fd, amount, copied_at, copied_at - offset
                    )
                except OSError as error:
                    if error.errno not in (
                        errno.EXDEV, errno.EINVAL, errno.ENOSYS, errno.ENOTSUP
                    ):
                        raise
                    block = os.pread(source_fd, amount, copied_at)
                    if not block:
                        raise OSError(errno.EIO, "short read while copying guest partition")
                    copied = os.pwrite(destination_fd, block, copied_at - offset) if any(block) else len(block)
                if copied <= 0:
                    raise OSError(errno.EIO, "short copy while publishing guest partition")
                copied_at += copied
            cursor = max(hole, cursor + 1)
        os.fsync(destination_fd)
    except BaseException:
        os.close(destination_fd)
        os.close(source_fd)
        partition.unlink(missing_ok=True)
        raise
    else:
        os.close(destination_fd)
        os.close(source_fd)


def select_package_archives(listing, package_names=None):
    requested = None if package_names is None else tuple(package_names)
    if requested is not None and (
        not requested
        or len(set(requested)) != len(requested)
        or any(not re.fullmatch(r"[a-z0-9][a-z0-9+_.-]*", name) for name in requested)
    ):
        raise ValueError("invalid package-name filter")
    names = []
    for line in listing.splitlines():
        fields = line.split("/")
        if len(fields) <= 5:
            continue
        name = fields[5]
        if not re.fullmatch(r"rynit[a-z0-9_.-]*\.pkg\.tar\.zst", name):
            continue
        if requested is None or any(name.startswith(f"{package}-") for package in requested):
            names.append(name)
    names = sorted(set(names))
    if requested is not None:
        missing = [
            package for package in requested
            if not any(name.startswith(f"{package}-") for name in names)
        ]
        if missing:
            raise RuntimeError(f"guest contains no archive for requested packages: {', '.join(missing)}")
    elif not names:
        raise RuntimeError("guest contains no Rynit package files to export")
    return names


def extract_artifacts(partition, image, *, packages=False, package_names=None):
    output = boot_files(image)[0].parent
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="extract-", dir=STATE) as temp:
        temp = Path(temp)
        for source, file in [("vmlinuz-linux", "vmlinuz"), ("initramfs-linux.img", "initramfs")]:
            out = temp / file
            run(["debugfs", "-R", f"dump /boot/{source} {out}", str(partition)])
            if not out.is_file() or out.stat().st_size < 1024:
                raise RuntimeError(f"missing guest boot file {source}")
            destination = output / file
            shutil.copy2(out, destination)
            out.unlink()
        if packages:
            listing = run(["debugfs", "-R", "ls -p /var/lib/rynit/packages", str(partition)],
                          stdout=subprocess.PIPE, text=True).stdout
            names = select_package_archives(listing, package_names)
            packages_dir = STATE / "packages"
            exported = packages_dir / image.stem
            exported.mkdir(parents=True, exist_ok=True)
            for name in sorted(names):
                out = temp / name
                run(["debugfs", "-R", f"dump /var/lib/rynit/packages/{name} {out}", str(partition)])
                read_package_metadata(out)
                destination = exported / name
                shutil.copy2(out, destination)
                out.unlink()
                # A repeated build can produce different bytes with the same
                # package name. Publish the just-verified artifact atomically.
                with tempfile.TemporaryDirectory(prefix=".publish-", dir=packages_dir) as staging:
                    link = Path(staging) / name
                    os.link(exported / name, link)
                    os.replace(link, packages_dir / name)
                print(exported / name)


def extract_kernel(image, *, packages=False):
    image = require_qemu_image_chain(image, "VM source image")
    # Converting the sparse qcow2 image and its root partition creates several
    # copies of the guest disk. Reserve worst-case space for both copies rather
    # than choosing a tmpfs that can hold only the converted disk.
    image_info = run(
        ["qemu-img", "info", "--output=json", str(image)],
        stdout=subprocess.PIPE,
        text=True,
    )
    try:
        virtual_size = json.loads(image_info.stdout)["virtual-size"]
    except (json.JSONDecodeError, KeyError, TypeError) as error:
        raise RuntimeError(f"cannot determine guest disk size for {image}") from error
    if not isinstance(virtual_size, int) or isinstance(virtual_size, bool) or virtual_size <= 0:
        raise RuntimeError(f"invalid guest disk size for {image}")
    required_free = 2 * virtual_size + 512 * 1024**2
    with tempfile.TemporaryDirectory(
        prefix="extract-", dir=scratch_storage(minimum_free=required_free)
    ) as temp:
        temp = Path(temp)
        run(["qemu-img", "convert", "-O", "raw", str(image), str(temp / "disk.raw")])
        copy_root_partition(temp / "disk.raw", temp / "partition.raw")
        label = subprocess.check_output(["blkid", "-p", "-s", "LABEL", "-o", "value", temp / "partition.raw"], text=True).strip()
        if label != "RYNIT_ARTIX":
            raise RuntimeError("failed to locate the guest root partition")
        extract_artifacts(temp / "partition.raw", image, packages=packages)


def guest_build_package_names(*, build_in_guest, rebuild_artix_package, with_extras):
    """Return the archives produced by this build, excluding inherited packages."""
    if rebuild_artix_package:
        return ("rynit-artix",)
    if not build_in_guest:
        return None
    names = ["rynit", "rynit-tools", "rynit-services"]
    optional = {
        "compat": ("rynit-compat",),
        "migrate": ("rynit-migrate",),
        "gaming": ("rynit-gaming",),
        "artix": ("rynit-artix",),
        "all": ("rynit-compat", "rynit-migrate", "rynit-gaming", "rynit-artix"),
    }
    if with_extras is not None:
        if with_extras not in optional:
            raise ValueError("unknown optional package selection")
        names.extend(optional[with_extras])
    return tuple(names)


def export_from_guest(
    image, boot_image, *, packages, memory, cpus, timeout, verbose=False, package_names=None
):
    """Copy artifacts to a bounded scratch filesystem mounted only by the guest."""
    # Package archives and boot files need far less than 128 MiB. Keep an
    # eightfold disk-cap reserve for the export guest's snapshot growth.
    with tempfile.TemporaryDirectory(
        prefix="export-", dir=scratch_storage(minimum_free=1024**3)
    ) as directory:
        disk = Path(directory) / "export.raw"
        with disk.open("xb") as stream:
            stream.truncate(128 * 1024 * 1024)
        run(["mkfs.ext4", "-q", "-L", "RYNIT_EXPORT", str(disk)])
        args = qemu(image, memory, cpus, snapshot=True)
        args += ["-drive", f"if=virtio,format=raw,file={disk},cache=none"]
        args = guest_kernel(args, "init=/usr/bin/bash", image=boot_image)
        if package_names is not None and not packages:
            raise ValueError("package_names requires package export to be enabled")
        if package_names is not None:
            requested = tuple(package_names)
            if (
                not requested
                or len(set(requested)) != len(requested)
                or any(not re.fullmatch(r"[a-z0-9][a-z0-9+_.-]*", name) for name in requested)
            ):
                raise ValueError("invalid package-name filter")
            requested_names = " ".join(requested)
            copy_packages = (
                f"for name in {requested_names}; do "
                "version=$(pacman -Q \"$name\" | awk '{print $2}'); "
                "package=/var/lib/rynit/packages/${name}-${version}-$(uname -m).pkg.tar.zst; "
                "test -f \"$package\"; "
                "cp \"$package\" /run/rynit-export/var/lib/rynit/packages/; "
                "done; "
            )
        else:
            copy_packages = (
                "while read -r name version; do "
                "package=/var/lib/rynit/packages/${name}-${version}-$(uname -m).pkg.tar.zst; "
                "test -f \"$package\"; "
                "cp \"$package\" /run/rynit-export/var/lib/rynit/packages/; "
                "done < <(pacman -Q | awk '$1 ~ /^rynit/ {print $1, $2}'); "
                if packages else ""
            )
        command = ("set -Ee; trap 'echo RYNIT_EXPORT_FAILED' ERR; "
                   "test \"$(cat /sys/class/dmi/id/product_name)\" = RynitLab; "
                   "test \"$(blkid -s LABEL -o value /dev/vdb)\" = RYNIT_EXPORT; "
                   "mkdir -p /run/rynit-export; mount -t ext4 -o nodev,nosuid,noexec /dev/vdb /run/rynit-export; "
                   "mkdir -p /run/rynit-export/boot /run/rynit-export/var/lib/rynit/packages; "
                   "cp /boot/vmlinuz-linux /boot/initramfs-linux.img /run/rynit-export/boot/; "
                   + copy_packages + "sync; umount /run/rynit-export; echo RYNIT_EXPORT_COMPLETE; "
                   "exec /usr/lib/initcpio/busybox poweroff -f")
        supervise(args, STATE / (image.stem + "-export.serial"), timeout, inject=command,
                  success="RYNIT_EXPORT_COMPLETE", echo=verbose)
        extract_artifacts(disk, image, packages=packages, package_names=package_names)


def provision(options):
    output = options.output.resolve()
    if not is_state_child(output) or output.exists():
        raise RuntimeError("provisioning output must be a new file in vm/state")
    # The guest disk is 12 GiB virtual. Require additional space for qcow2
    # metadata, the extracted boot files, and a safe margin before touching it.
    scratch_storage(minimum_free=15 * 1024**3)
    label, live = prepare_iso(options.iso.resolve())
    pending = STATE / f"{output.stem}.provisioning.qcow2"
    if pending.exists():
        raise RuntimeError(f"preserved prior provisioning disk {pending}")
    disk_size = "12G"
    run(["qemu-img", "create", "-f", "qcow2", str(pending), disk_size])
    with tempfile.TemporaryDirectory(prefix="seed-", dir=STATE) as temp:
        seed = mkseed(Path(temp), lambda stage: shutil.copy2(ROOT / "vm/guest-provision.sh", stage))
        args = qemu(pending, options.memory, options.cpus, seed=seed) + [
            "-drive", f"media=cdrom,readonly=on,format=raw,file={options.iso.resolve()}",
            "-kernel", str(live / "boot/vmlinuz-x86_64"), "-initrd", str(live / "boot/initramfs-x86_64.img"),
            "-append", f"label={label} console=ttyS0,115200n8 init=/usr/bin/bash panic=1"]
        command = "mkdir -p /run/seed; mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/seed && bash /run/seed/guest-provision.sh"
        supervise(args, STATE / (output.stem + "-provision.serial"), max(options.timeout, 900), inject=command, success="RYNIT_PROVISION_COMPLETE", echo=options.verbose)
    pending.rename(output)
    extract_kernel(output)


def build_compare_boot():
    target = cargo_target()
    command = ["cargo", "build", "--locked", "--release", "--target-dir", target,
               "--package", "rynit", "--example", "compare-boot"]
    subprocess.run(command, cwd=ROOT, env=comparison_build_environment(), check=True)
    helper = target / "release" / "examples" / "compare-boot"
    if not helper.is_file():
        raise RuntimeError("the comparison helper build did not produce compare-boot")
    return helper


def comparison_build_environment():
    environment = env()
    path = environment.get("PATH")
    target_linker = "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER"
    cc = environment.get("CC") or shutil.which("cc", path=path)
    linker = environment.get(target_linker) or cc
    if not cc or not linker:
        zig_cc = SOURCE_STATE / "zig-cc-clippy.sh"
        if zig_cc.is_file():
            cc = cc or str(zig_cc)
            linker = linker or str(zig_cc)
    if not cc:
        cc = linker
    if cc:
        environment.setdefault("CC", cc)
    if linker:
        environment.setdefault(target_linker, linker)

    if not environment.get("AR") and not shutil.which("ar", path=path):
        zig_ar = SOURCE_STATE / "zig-ar.sh"
        if zig_ar.is_file():
            environment["AR"] = str(zig_ar)
    if not environment.get("RANLIB") and not shutil.which("ranlib", path=path):
        zig_ranlib = SOURCE_STATE / "zig-ranlib.sh"
        if zig_ranlib.is_file():
            environment["RANLIB"] = str(zig_ranlib)
    return environment


def stage_compare_runtime(path, helper):
    shutil.copy2(helper, path / "compare-boot")
    shutil.copy2(ROOT / "vm" / "guest-compare-init.sh", path / "guest-compare-init.sh")


def prepare_systemd(options):
    from compare_fixture import stage_compare

    base, output = options.base.resolve(), options.output.resolve()
    if not base.is_file() or not is_state_child(base) or not is_state_child(output) or output.exists():
        raise RuntimeError("provide an existing Artix guest and a new output under vm/state")
    if boot_files(output)[0].parent.exists():
        raise RuntimeError("the output already has boot artifacts")
    scratch_storage(minimum_free=9 * 1024**3)
    archive = STATE / "arch-bootstrap" / "rootfs.tar.zst"
    run(["bash", ROOT / "vm/fetch-arch-bootstrap.sh"])
    helper = build_compare_boot()
    source_boot = ensure_boot_files(base)

    with tempfile.TemporaryDirectory(prefix="arch-compare-", dir=STATE) as temp:
        temp = Path(temp)
        def stage(path):
            shutil.copy2(archive, path / "rootfs.tar.zst")
            stage_compare(path / "compare", rival="systemd")
            stage_compare_runtime(path, helper)
            shutil.copy2(ROOT / "vm" / "guest-compare-systemd.sh", path)

        seed = mkseed(temp, stage)
        pending = output.with_suffix(".pending.qcow2")
        if pending.exists():
            raise RuntimeError(f"preserved prior provisioning disk {pending}")
        run(["qemu-img", "create", "-f", "qcow2", pending, "4G"])
        args = qemu(base, options.memory, options.cpus, seed=seed, snapshot=True)
        args += ["-drive", f"if=virtio,format=qcow2,file={pending},cache=none"]
        args = guest_kernel(args, "init=/usr/bin/bash", image=base)
        command = ("mkdir -p /run/seed && mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/seed "
                   "&& bash /run/seed/guest-compare-systemd.sh")
        supervise(args, STATE / f"{output.stem}-provision.serial", max(180, options.timeout),
                  inject=command, success="RYNIT_ARCH_COMPARE_COMPLETE", echo=options.verbose)
        run(["qemu-img", "check", pending])
        target_boot = boot_files(output)
        target_boot[0].parent.mkdir(parents=True)
        for src, dst in zip(source_boot, target_boot, strict=True):
            shutil.copy2(src, dst)
        pending.rename(output)


def prepare_busybox(options):
    from compare_fixture import stage_compare

    base, output = options.base.resolve(), options.output.resolve()
    if not base.is_file() or not is_state_child(base) or not is_state_child(output) or output.exists():
        raise RuntimeError("provide an existing Arch console guest and a new output under vm/state")
    source_boot = boot_files(base)
    if not all(path.is_file() for path in source_boot):
        raise RuntimeError("the Arch base must already have pinned kernel and initramfs artifacts")
    scratch_storage(minimum_free=9 * 1024**3)
    helper = build_compare_boot()
    pending = output.with_suffix(".pending.qcow2")
    if pending.exists():
        raise RuntimeError(f"preserved prior provisioning disk {pending}")

    with tempfile.TemporaryDirectory(prefix="busybox-compare-", dir=STATE) as temp:
        temp = Path(temp)

        def stage(path):
            stage_compare(path / "compare", rival="busybox")
            shutil.copy2(ROOT / "vm/guest-compare-busybox-prepare.sh", path)
            stage_compare_runtime(path, helper)

        seed = mkseed(temp, stage)
        run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", base, pending])
        args = qemu(pending, options.memory, options.cpus, seed=seed)
        args = guest_kernel(args, "init=/usr/bin/bash", image=base, root_label="RYNIT_ARCH")
        command = (
            "mkdir -p /run/rynit-seed && "
            "mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/rynit-seed && "
            "bash /run/rynit-seed/guest-compare-busybox-prepare.sh"
        )
        supervise(
            args,
            STATE / f"{output.stem}-provision.serial",
            max(options.timeout, 900),
            inject=command,
            success="RYNIT_BUSYBOX_FIXTURE_PREPARED version=1.36.1-4",
        )
        run(["qemu-img", "check", pending])
        output_kernel = boot_files(output)
        output_kernel[0].parent.mkdir(parents=True)
        for source, destination in zip(source_boot, output_kernel, strict=True):
            shutil.copy2(source, destination)
        pending.rename(output)


def prepare_sysvinit(options):
    from compare_fixture import stage_compare

    base, output = options.base.resolve(), options.output.resolve()
    archive = options.source.resolve()
    if (not base.is_file() or not is_state_child(base)
            or not is_state_child(output) or output.exists()
            or not archive.is_file() or not is_state_child(archive)):
        raise RuntimeError("provide an existing Arch guest, pinned SysVinit source archive, and new output under vm/state")
    source_boot = boot_files(base)
    if not all(path.is_file() for path in source_boot):
        raise RuntimeError("the Arch base must already have pinned kernel and initramfs artifacts")
    if sha256_file(archive) != "793d7427e219f1ccf122e7c55655cef5f3419adc620ec2ee0ed557e8c94b438f":
        raise RuntimeError("SysVinit source archive SHA-256 does not match pinned version 3.18")
    scratch_storage(minimum_free=9 * 1024**3)
    helper = build_compare_boot()
    pending = output.with_suffix(".pending.qcow2")
    if pending.exists():
        raise RuntimeError(f"preserved prior provisioning disk {pending}")

    with tempfile.TemporaryDirectory(prefix="sysvinit-compare-", dir=STATE) as temp:
        temp = Path(temp)

        def stage(path):
            stage_compare(path / "compare", rival="sysvinit")
            shutil.copy2(ROOT / "vm/guest-compare-sysvinit-prepare.sh", path)
            shutil.copy2(archive, path / archive.name)
            stage_compare_runtime(path, helper)

        seed = mkseed(temp, stage)
        run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", base, pending])
        args = qemu(pending, options.memory, options.cpus, seed=seed)
        args = guest_kernel(args, "init=/usr/bin/bash", image=base, root_label="RYNIT_ARCH")
        command = (
            "mkdir -p /run/rynit-seed && "
            "mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/rynit-seed && "
            "bash /run/rynit-seed/guest-compare-sysvinit-prepare.sh"
        )
        supervise(
            args,
            STATE / f"{output.stem}-provision.serial",
            max(options.timeout, 900),
            inject=command,
            success="RYNIT_SYSVINIT_FIXTURE_PREPARED version=3.18",
            echo=options.verbose,
        )
        run(["qemu-img", "check", pending])
        output_kernel = boot_files(output)
        output_kernel[0].parent.mkdir(parents=True)
        for source, destination in zip(source_boot, output_kernel, strict=True):
            shutil.copy2(source, destination)
        pending.rename(output)


def prepare_shepherd(options):
    from compare_fixture import stage_compare

    base, output = options.base.resolve(), options.output.resolve()
    shepherd_archive, fibers_archive = options.shepherd_source.resolve(), options.fibers_source.resolve()
    expected_sources = {
        shepherd_archive: "e488c585c8418df6e8f476dca81b72910f337c9cd3608fb467de5260004000d6",
        fibers_archive: "569b742dbab5680a9a0bcd70843787dabb713c0cc02eb7f594767d762f65503e",
    }
    if (not base.is_file() or not is_state_child(base)
            or not is_state_child(output) or output.exists()
            or any(not path.is_file() or not is_state_child(path) for path in expected_sources)):
        raise RuntimeError("provide an existing Arch guest, pinned GNU Shepherd/Fibers archives, and a new output under vm/state")
    if any(sha256_file(path) != digest for path, digest in expected_sources.items()):
        raise RuntimeError("GNU Shepherd or Fibers source archive SHA-256 did not match its pin")
    source_boot = boot_files(base)
    if not all(path.is_file() for path in source_boot):
        raise RuntimeError("the Arch base must already have pinned kernel and initramfs artifacts")
    scratch_storage(minimum_free=9 * 1024**3)
    helper = build_compare_boot()
    pending = output.with_suffix(".pending.qcow2")
    resume = options.resume
    if resume:
        if not pending.is_file() or not is_state_child(pending):
            raise RuntimeError(f"cannot resume; pending Shepherd overlay is missing: {pending}")
        info = json.loads(run(
            ["qemu-img", "info", "--output=json", str(pending)],
            stdout=subprocess.PIPE, text=True,
        ).stdout)
        backing_name = info.get("backing-filename") if isinstance(info, dict) else None
        if not isinstance(backing_name, str) or not backing_name:
            raise RuntimeError("pending Shepherd overlay has no backing image")
        backing = Path(backing_name)
        if not backing.is_absolute():
            backing = pending.parent / backing
        if backing.resolve() != base:
            raise RuntimeError("pending Shepherd overlay is backed by a different Arch image")
    elif pending.exists():
        raise RuntimeError(f"preserved prior provisioning disk {pending}; use --resume after reviewing it")

    with tempfile.TemporaryDirectory(prefix="shepherd-compare-", dir=STATE) as temp:
        temp = Path(temp)

        def stage(path):
            stage_compare(path / "compare", rival="shepherd")
            shutil.copy2(ROOT / "vm/guest-compare-shepherd-prepare.sh", path)
            shutil.copy2(shepherd_archive, path / shepherd_archive.name)
            shutil.copy2(fibers_archive, path / fibers_archive.name)
            stage_compare_runtime(path, helper)

        seed = mkseed(temp, stage)
        if not resume:
            run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", base, pending])
        args = qemu(pending, options.memory, options.cpus, seed=seed)
        args = guest_kernel(args, "init=/usr/bin/bash", image=base, root_label="RYNIT_ARCH")
        command = (
            "mkdir -p /run/rynit-seed && "
            "mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/rynit-seed && "
            "bash /run/rynit-seed/guest-compare-shepherd-prepare.sh"
        )
        provision_log = STATE / f"{output.stem}-provision{'-resume' if resume else ''}.serial"
        supervise(
            args,
            provision_log,
            max(options.timeout, 1800),
            inject=command,
            success="RYNIT_SHEPHERD_FIXTURE_PREPARED shepherd=1.0.9 fibers=1.3.0",
            echo=options.verbose,
        )
        run(["qemu-img", "check", pending])
        output_kernel = boot_files(output)
        output_kernel[0].parent.mkdir(parents=True)
        for source, destination in zip(source_boot, output_kernel, strict=True):
            shutil.copy2(source, destination)
        pending.rename(output)


def prepare_finit(options):
    from compare_fixture import stage_compare

    base, output = options.base.resolve(), options.output.resolve()
    archives = {
        options.finit_source.resolve(): "ca8b489a0ed99c17c0288e9e65e325a8f14af3734dfecf58f516c0a6f884e903",
        options.libite_source.resolve(): "0550ac5670836db85569786e00860d1d6999df8f74005307c290371c990e1dbd",
        options.libuev_source.resolve(): "1d171c572ca48ddd6763f76c54e77d021d4ca7beb007610f7c1fec903511977b",
    }
    if (not base.is_file() or not is_state_child(base)
            or not is_state_child(output) or output.exists()
            or any(not path.is_file() or not is_state_child(path) for path in archives)):
        raise RuntimeError("provide an existing Arch guest, pinned Finit/library source archives, and a new output under vm/state")
    for archive, expected in archives.items():
        if sha256_file(archive) != expected:
            raise RuntimeError(f"source archive SHA-256 did not match its pin: {archive.name}")
    source_boot = boot_files(base)
    if not all(path.is_file() for path in source_boot):
        raise RuntimeError("the Arch base must already have pinned kernel and initramfs artifacts")
    scratch_storage(minimum_free=9 * 1024**3)
    pending = output.with_suffix(".pending.qcow2")
    resume = options.resume
    if resume:
        if not pending.is_file() or not is_state_child(pending):
            raise RuntimeError(f"cannot resume; pending Finit overlay is missing: {pending}")
        info = json.loads(run(
            ["qemu-img", "info", "--output=json", str(pending)],
            stdout=subprocess.PIPE, text=True,
        ).stdout)
        backing_name = info.get("backing-filename") if isinstance(info, dict) else None
        if not isinstance(backing_name, str) or not backing_name:
            raise RuntimeError("pending Finit overlay has no backing image")
        backing = Path(backing_name)
        if not backing.is_absolute():
            backing = pending.parent / backing
        if backing.resolve() != base:
            raise RuntimeError("pending Finit overlay is backed by a different Arch image")
    elif pending.exists():
        raise RuntimeError(f"preserved prior provisioning disk {pending}; use --resume after reviewing it")
    with tempfile.TemporaryDirectory(prefix="finit-compare-", dir=STATE) as temp:
        temp = Path(temp)

        def stage(path):
            stage_compare(path / "compare", rival="finit")
            shutil.copy2(ROOT / "vm/guest-compare-finit-prepare.sh", path)
            shutil.copy2(ROOT / "vm/guest-compare-finit-tmpfiles.sh", path)
            shutil.copy2(ROOT / "vm/guest-compare-init.sh", path)
            source = path / "rynit-source"
            source.mkdir()
            shutil.copy2(ROOT / "Cargo.toml", source / "Cargo.toml")
            shutil.copy2(ROOT / "Cargo.lock", source / "Cargo.lock")
            shutil.copytree(ROOT / "crates", source / "crates",
                            ignore=shutil.ignore_patterns("target", ".git"))
            for archive in archives:
                shutil.copy2(archive, path / archive.name)

        seed = mkseed(temp, stage)
        if not resume:
            run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", base, pending])
        args = qemu(pending, options.memory, options.cpus, seed=seed)
        args = guest_kernel(args, "init=/usr/bin/bash", image=base, root_label="RYNIT_ARCH")
        command = (
            "mkdir -p /run/rynit-seed && "
            "mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/rynit-seed && "
            "bash /run/rynit-seed/guest-compare-finit-prepare.sh"
        )
        supervise(
            args,
            STATE / f"{output.stem}-provision{'-resume' if resume else ''}.serial",
            max(options.timeout, 3600),
            inject=command,
            success="RYNIT_FINIT_FIXTURE_PREPARED finit=4.17 libite=2.6.2 libuev=2.4.1",
            echo=options.verbose,
        )
        run(["qemu-img", "check", pending])
        output_kernel = boot_files(output)
        output_kernel[0].parent.mkdir(parents=True)
        for source, destination in zip(source_boot, output_kernel, strict=True):
            shutil.copy2(source, destination)
        pending.rename(output)


def refresh_finit_bootstrap(options):
    base, output = options.base.resolve(), options.output.resolve()
    if not base.is_file() or not is_state_child(base) or not is_state_child(output) or output.exists():
        raise RuntimeError("provide an existing Finit guest and a new output under vm/state")
    source_boot = boot_files(base)
    if not all(path.is_file() for path in source_boot):
        raise RuntimeError("the Finit base must already have pinned kernel and initramfs artifacts")
    scratch_storage(minimum_free=9 * 1024**3)
    pending = output.with_suffix(".pending.qcow2")
    if pending.exists():
        raise RuntimeError(f"preserved prior bootstrap-refresh disk {pending}")

    with tempfile.TemporaryDirectory(prefix="finit-refresh-", dir=STATE) as temp:
        temp = Path(temp)

        def stage(path):
            shutil.copy2(ROOT / "vm/guest-compare-finit-refresh.sh", path)
            shutil.copy2(ROOT / "vm/guest-compare-finit-tmpfiles.sh", path)
            shutil.copy2(ROOT / "vm/guest-compare-init.sh", path)

        seed = mkseed(temp, stage)
        run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", base, pending])
        args = qemu(pending, options.memory, options.cpus, seed=seed)
        args = guest_kernel(args, "init=/usr/bin/bash", image=base, root_label="RYNIT_ARCH")
        command = (
            "mkdir -p /run/rynit-seed && "
            "mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/rynit-seed && "
            "bash /run/rynit-seed/guest-compare-finit-refresh.sh"
        )
        supervise(
            args,
            STATE / f"{output.stem}-refresh.serial",
            max(options.timeout, 180),
            inject=command,
            success=(
                "RYNIT_FINIT_TMPFILES_ADAPTED disabled="
                "home,portables,systemd-nspawn,journal-nocow,systemd-tmp,"
                "systemd,tpm2-tss-fapi q=directory"
            ),
            echo=options.verbose,
        )
        run(["qemu-img", "check", pending])
        output_kernel = boot_files(output)
        output_kernel[0].parent.mkdir(parents=True)
        for source, destination in zip(source_boot, output_kernel, strict=True):
            shutil.copy2(source, destination)
        pending.rename(output)


def systemd_desktop_package_set():
    """Return the current packaged Rynit desktop components for the Arch fixture."""
    expected = {
        "rynit": ("0.1.0-68", STATE / "packages"),
        "rynit-tools": ("0.1.0-68", STATE / "packages"),
        "rynit-services": ("0.1.0-68", STATE / "packages"),
        "rynit-artix": ("0.1.0-21", STATE / "packages" / "r68-desktop-artix-only"),
    }
    packages = []
    for name, (version, package_directory) in expected.items():
        matches = sorted(package_directory.glob(f"{name}-{version}-*.pkg.tar.zst"))
        if len(matches) != 1:
            raise RuntimeError(f"expected one saved {name} package in {package_directory}")
        archive = matches[0]
        compressed = run(["zstd", "-dc", str(archive)], stdout=subprocess.PIPE).stdout
        metadata = run(
            ["tar", "-xOf", "-", ".PKGINFO"], input=compressed,
            stdout=subprocess.PIPE,
        ).stdout.decode()
        fields = dict(re.findall(r"^(pkgname|pkgver|arch)\s*=\s*(\S+)\s*$", metadata, re.M))
        if fields != {"pkgname": name, "pkgver": version, "arch": "x86_64"}:
            raise RuntimeError(f"saved {name} package metadata does not match the r68 desktop fixture")
        packages.append(archive)
    return packages


def prepare_systemd_desktop(options):
    """Build a disposable Arch-root desktop fixture; retain the systemd base."""
    base, output = options.base.resolve(), options.output.resolve()
    if not base.is_file() or not is_state_child(base) or not is_state_child(output) or output.exists():
        raise RuntimeError("provide an existing Arch systemd guest and a new output under vm/state")
    if boot_files(output)[0].parent.exists():
        raise RuntimeError("the output already has boot artifacts")
    if not (STATE / "installed" / base.name / "vmlinuz").is_file():
        raise RuntimeError("the Arch systemd image needs extracted kernel and initramfs files")
    scratch_storage(minimum_free=6 * 1024**3)
    package_archives = systemd_desktop_package_set()
    source_boot = ensure_boot_files(base)

    with tempfile.TemporaryDirectory(prefix="arch-systemd-desktop-", dir=STATE) as temporary:
        temporary = Path(temporary)

        def stage(directory):
            (directory / "packages").mkdir()
            for archive in package_archives:
                shutil.copy2(archive, directory / "packages" / archive.name)
            for filename in (
                "guest-systemd-desktop-setup.sh",
                "guest-systemd-desktop-ready.sh",
                "guest-interactive-account.sh",
                "guest-desktop-session.sh",
            ):
                shutil.copy2(ROOT / "vm" / filename, directory / filename)

        seed = mkseed(temporary, stage)
        pending = output.with_suffix(".pending.qcow2")
        resume = getattr(options, "resume", False)
        if resume:
            if not pending.is_file() or not is_state_child(pending):
                raise RuntimeError(f"cannot resume; pending systemd desktop overlay is missing: {pending}")
            info = json.loads(run(
                ["qemu-img", "info", "--output=json", str(pending)],
                stdout=subprocess.PIPE, text=True,
            ).stdout)
            backing_name = info.get("backing-filename") if isinstance(info, dict) else None
            if not isinstance(backing_name, str) or not backing_name:
                raise RuntimeError("pending systemd desktop overlay has no backing image")
            backing = Path(backing_name)
            if not backing.is_absolute():
                backing = pending.parent / backing
            if backing.resolve() != base:
                raise RuntimeError("pending systemd desktop overlay is backed by a different Arch image")
            run(["qemu-img", "check", pending])
        else:
            if pending.exists():
                raise RuntimeError(f"preserved prior systemd desktop overlay {pending}; use --resume after reviewing it")
            run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", str(base), pending])
        args = qemu(pending, options.memory, options.cpus, seed=seed)
        args = guest_kernel(args, "init=/usr/bin/bash", image=base, root_label="RYNIT_ARCH")
        command = (
            "mkdir -p /run/seed && mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/seed "
            "&& bash /run/seed/guest-systemd-desktop-setup.sh"
        )
        supervise(
            args,
            STATE / f"{output.stem}-provision.serial",
            max(1800, options.timeout),
            inject=command,
            success="RYNIT_SYSTEMD_DESKTOP_SETUP_COMPLETE",
            echo=options.verbose,
        )
        run(["qemu-img", "check", pending])
        flattened = temporary / "systemd-desktop.qcow2"
        run(["qemu-img", "convert", "-O", "qcow2", pending, flattened])
        run(["qemu-img", "check", flattened])
        output.parent.mkdir(parents=True, exist_ok=True)
        os.replace(flattened, output)
        run(["qemu-img", "check", output])
        pending.unlink()

    target_boot = boot_files(output)
    target_boot[0].parent.mkdir(parents=True, exist_ok=True)
    for source, destination in zip(source_boot, target_boot, strict=True):
        copy_file_atomic(source, destination)


def enable_debug_assertions_for_manager(pkgbuild):
    command = "cargo build --release --locked --bins"
    if pkgbuild.count(command) != 1:
        raise RuntimeError("could not identify the Rynit PKGBUILD build command")
    return pkgbuild.replace(
        command,
        "CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true " + command,
        1,
    )


def create_guest_source_archive(destination):
    """Archive build sources and fixtures, excluding stored build artifacts."""

    def excluded(name):
        return any(name == root or name.startswith(root + "/") for root in GUEST_SOURCE_EXCLUDES)

    def add(source, name, archive):
        if excluded(name):
            return
        archive.add(source, arcname=name, recursive=False)
        if source.is_dir() and not source.is_symlink():
            for child in sorted(source.iterdir()):
                child_name = (Path(name) / child.relative_to(source)).as_posix()
                add(child, child_name, archive)

    with tarfile.open(destination, "w") as archive:
        for name in GUEST_BUILD_SOURCES:
            add(ROOT / name, name, archive)


def validate_package_archives(directory, *, optional_only=False):
    """Return known x86_64 Rynit archives, optionally excluding the core."""
    directory = Path(directory).expanduser().resolve()
    if not directory.is_dir():
        raise RuntimeError(f"Rynit package directory does not exist: {directory}")
    archives = sorted(directory.glob("*.pkg.tar.zst"))
    found = {}
    for archive in archives:
        matches = [name for name in RYNIT_PACKAGE_NAMES if archive.name.startswith(name + "-")]
        if not matches:
            raise RuntimeError(f"unrecognized Rynit package archive: {archive.name}")
        package_name = max(matches, key=len)
        if optional_only and package_name in CORE_RYNIT_PACKAGE_NAMES:
            raise RuntimeError(f"optional package install cannot include core package {package_name}")
        if package_name in found:
            raise RuntimeError(f"duplicate {package_name} package archives")
        if not archive.is_file():
            raise RuntimeError(f"Rynit package archive is not a regular file: {archive}")
        metadata = read_package_metadata(archive)
        fields = dict(re.findall(r"^(pkgname|arch)\s*=\s*(\S+)\s*$", metadata, re.M))
        if fields.get("pkgname") != package_name or fields.get("arch") not in {"x86_64", "any"}:
            raise RuntimeError(f"package metadata mismatch in {archive.name}")
        found[package_name] = archive
    if not found:
        raise RuntimeError("package install needs at least one Rynit archive")
    missing = CORE_RYNIT_PACKAGE_NAMES - found.keys()
    if missing and not optional_only:
        raise RuntimeError("package install needs the core packages: " + ", ".join(sorted(missing)))
    return [found[name] for name in sorted(found)]


def read_package_metadata(archive):
    """Read only the bounded .PKGINFO member from an Arch package archive.

    Python 3.14 can read zstd-compressed tar files directly. Older Python
    versions can use bsdtar when installed; package preflight must otherwise
    fail clearly before starting a VM.
    """
    archive = Path(archive)
    try:
        with tarfile.open(archive, mode="r:*") as package:
            try:
                member = package.extractfile(".PKGINFO")
            except KeyError as error:
                raise RuntimeError(f"package archive has no .PKGINFO: {archive.name}") from error
            if member is None:
                raise RuntimeError(f"package archive has no readable .PKGINFO: {archive.name}")
            metadata = member.read(64 * 1024 + 1)
            if len(metadata) > 64 * 1024:
                raise RuntimeError(f"package metadata is oversized in {archive.name}")
            return metadata.decode("utf-8")
    except (tarfile.TarError, OSError, EOFError, UnicodeDecodeError) as error:
        bsdtar = shutil.which("bsdtar")
        if bsdtar is None:
            raise RuntimeError(
                f"cannot read .PKGINFO from {archive.name}; use Python 3.14+ or install bsdtar"
            ) from error
        try:
            result = run(
                [bsdtar, "-xOf", str(archive), ".PKGINFO"],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                check=True,
            )
        except (OSError, subprocess.CalledProcessError) as fallback_error:
            raise RuntimeError(f"cannot read .PKGINFO from {archive.name}") from fallback_error
        if len(result.stdout.encode("utf-8")) > 64 * 1024:
            raise RuntimeError(f"package metadata is oversized in {archive.name}")
        return result.stdout


def stage_deploy(stage, options, target):
    (stage / "bin").mkdir()
    if options.refresh_fixtures:
        (stage / "fixtures-only").touch()
        if getattr(options, "vm_reexec_test", False):
            (stage / "reexec-test-binary").touch()
            shutil.copy2(target / "rynit", stage / "bin" / "rynit")
    elif getattr(options, "install_optional_packages", None):
        (stage / "optional-packages-only").touch()
        package_dir = stage / "packages"
        package_dir.mkdir()
        for archive in validate_package_archives(
            options.install_optional_packages, optional_only=True
        ):
            shutil.copy2(archive, package_dir / archive.name)
    elif getattr(options, "rebuild_artix_package", False):
        (stage / "artix-package-only").touch()
        artix_source = stage / "artix-source"
        shutil.copytree(ROOT / "packaging/artix/artix", artix_source / "packaging/artix/artix")
        shutil.copytree(ROOT / "services/artix", artix_source / "services/artix")
        shutil.copytree(ROOT / "services/user", artix_source / "services/user")
        shutil.copy2(ROOT / "packaging/artix/artix/PKGBUILD", artix_source / "PKGBUILD")
        shutil.copy2(ROOT / "LICENSE", artix_source / "LICENSE")
    elif options.install_packages:
        (stage / "packages-only").touch()
        package_dir = stage / "packages"
        package_dir.mkdir()
        for archive in validate_package_archives(options.install_packages):
            shutil.copy2(archive, package_dir / archive.name)
    elif not options.build_in_guest:
        for name in ["rynit", "rynctl", "rynlog", "rynlogd", "rynalyze", "rynit-hostname", "rynit-mount", "rynit-fsck"]:
            shutil.copy2(target / name, stage / "bin" / name)
    if not (
        options.build_in_guest
        or options.install_packages
        or options.install_optional_packages
    ):
        for fixture in ["lab-fixture", "schedule-work", "pam-session"]:
            shutil.copy2(target / "examples" / fixture, stage / "bin" / fixture)
    shutil.copytree(ROOT / "services/system", stage / "system")
    lab_ignore = (
        None
        if getattr(options, "vm_reexec_test", False)
        else shutil.ignore_patterns("reexec-*", "display-manager-reexec-*")
    )
    shutil.copytree(ROOT / "vm/services", stage / "lab", ignore=lab_ignore)
    for name in ["guest-deploy.sh", "guest-artix-package-rebuild.sh", "guest-smoke.sh", "guest-logging.sh", "guest-schedule.sh", "guest-activation.sh", "guest-socket.sh", "guest-mount.sh", "guest-automount.sh", "guest-forking.sh", "guest-fstab-setup.sh", "guest-fstab.sh", "guest-artix.sh", "guest-session.sh", "guest-interactive-account.sh", "guest-dinit-desktop-init.sh", "guest-isolation-setup.sh", "guest-isolation-test.sh", "guest-delegation-setup.sh", "guest-delegation-test.sh", "guest-delegation-worker.sh", "guest-desktop-session.sh", "guest-display-manager.sh", "guest-restart-policies.sh", "guest-build.sh", "guest-reexec-calendar.sh", "guest-reexec-path-setup.sh", "guest-reexec-path.sh", "guest-reexec-socket.sh", "guest-reexec-automount.sh", "guest-reexec-mount.sh", "guest-reexec-active-automount.sh", "guest-reexec-automount-refusal.sh"]:
        shutil.copy2(ROOT / "vm" / name, stage)
    if options.desktop_guest:
        shutil.copy2(ROOT / "vm/guest-install-desktop.sh", stage)
    if options.compare_guest:
        from compare_fixture import stage_compare, stage_graph_scale
        stage_compare(stage / "compare", rival=options.compare_rival)
        if options.compare_rival:
            shutil.copy2(ROOT / "vm" / f"guest-compare-{options.compare_rival}.sh", stage)
        if not options.build_in_guest:
            shutil.copy2(target / "examples/compare-boot", stage / "bin/compare-boot")
        shutil.copy2(ROOT / "vm/guest-compare-init.sh", stage)
        if options.compare_graph:
            (stage / "compile-compare-graph").touch()
            stage_graph_scale(stage / "compare" / "rynit", options.compare_extra_units)
        if options.compare_candidate:
            candidate = stage / "compare/candidate/rynit"
            candidate.parent.mkdir()
            with candidate.open("wb") as binary:
                run(["bsdtar", "-xOf", str(options.compare_candidate.resolve()), "usr/bin/rynit"], stdout=binary)
            with candidate.open("rb") as binary:
                if binary.read(4) != b"\x7fELF":
                    raise RuntimeError("candidate package did not contain a Rynit ELF binary")
            candidate.chmod(0o755)
        compare_target_cpu = getattr(options, "compare_target_cpu", None)
        if compare_target_cpu:
            if compare_target_cpu != "znver2":
                raise RuntimeError("unsupported comparison target CPU")
            (stage / "compare-target-cpu").write_text(compare_target_cpu + "\n")
        compare_allocator = getattr(options, "compare_allocator", None)
        if compare_allocator:
            if compare_allocator != "mimalloc-secure":
                raise RuntimeError("unsupported comparison allocator")
            (stage / "compare-allocator").write_text(compare_allocator + "\n")
    if getattr(options, "desktop_openrc", False):
        (stage / "desktop-openrc").touch()
        shutil.copy2(ROOT / "vm/guest-openrc-desktop-setup.sh", stage)
        shutil.copy2(ROOT / "vm/guest-openrc-desktop-init.sh", stage)
    if getattr(options, "desktop_s6", False):
        (stage / "desktop-s6").touch()
        shutil.copy2(ROOT / "vm/guest-s6-desktop-setup.sh", stage)
        shutil.copy2(ROOT / "vm/guest-s6-desktop-init.sh", stage)
    if getattr(options, "desktop_runit", False):
        (stage / "desktop-runit").touch()
        shutil.copy2(ROOT / "vm/guest-runit-desktop-setup.sh", stage)
        shutil.copy2(ROOT / "vm/guest-runit-desktop-init.sh", stage)
    if options.refresh_fixtures and getattr(options, "vm_reexec_test", False):
        (stage / "fixture-reexec-system-units").touch()
    if options.build_in_guest:
        (stage / "build-in-guest").touch()
        if getattr(options, "epoll_diagnostics", False):
            (stage / "with-epoll-diagnostics").touch()
        if getattr(options, "vm_reexec_test", False):
            (stage / "with-vm-reexec-test").touch()
        manager_tests = getattr(options, "manager_tests", None)
        if manager_tests:
            (stage / "manager-tests").write_text("\n".join(manager_tests) + "\n")
        if options.with_extras:
            (stage / "with-extras").write_text(options.with_extras + "\n")
        pkgbuild = ROOT / "packaging/artix/PKGBUILD"
        if options.debug_manager_audit:
            (stage / "PKGBUILD").write_text(
                enable_debug_assertions_for_manager(pkgbuild.read_text())
            )
        else:
            shutil.copy2(pkgbuild, stage)
        create_guest_source_archive(stage / "source.tar")


def deploy(options):
    base = options.base.resolve()
    if not base.is_file() or not is_state_child(base):
        raise RuntimeError("use the Artix base or an existing lab image in vm/state")
    manager_tests = getattr(options, "manager_tests", None)
    if manager_tests and not options.build_in_guest:
        raise RuntimeError("--manager-test requires --build-in-guest")
    if options.with_extras and not options.build_in_guest:
        raise RuntimeError("--with-extras requires --build-in-guest")
    if options.with_extras and options.rebuild_artix_package:
        raise RuntimeError("--with-extras cannot be combined with --rebuild-artix-package")
    if options.debug_manager_audit and not options.build_in_guest:
        raise RuntimeError("--debug-manager-audit requires --build-in-guest")
    if options.epoll_diagnostics and not options.build_in_guest:
        raise RuntimeError("--epoll-diagnostics requires --build-in-guest")
    if options.rebuild_artix_package and (
        options.compare_guest or options.desktop_openrc or options.desktop_s6 or options.desktop_runit
    ):
        raise RuntimeError("--rebuild-artix-package cannot be combined with comparison staging")
    if getattr(options, "vm_reexec_test", False) and not (
        options.build_in_guest or options.install_packages or options.refresh_fixtures
    ):
        raise RuntimeError(
            "--vm-reexec-test requires a test package build, saved package set, or fixture refresh"
        )
    if options.desktop_guest and not (
        options.refresh_fixtures
        or options.build_in_guest
        or options.install_packages
        or options.install_optional_packages
    ):
        raise RuntimeError("--desktop-guest requires a package or fixture deployment")
    if getattr(options, "desktop_openrc", False) and not (
        options.compare_guest and options.compare_rival == "openrc"
    ):
        raise RuntimeError("--desktop-openrc requires --compare-guest --compare-openrc")
    if getattr(options, "desktop_s6", False) and not (
        options.compare_guest and options.compare_rival == "s6"
    ):
        raise RuntimeError("--desktop-s6 requires --compare-guest --compare-s6")
    if getattr(options, "desktop_runit", False) and not (
        options.compare_guest and options.compare_rival == "runit"
    ):
        raise RuntimeError("--desktop-runit requires --compare-guest --compare-runit")
    if (options.compare_candidate or options.compare_rival or options.compare_graph) and not options.compare_guest:
        raise RuntimeError("comparison options require --compare-guest")
    compare_target_cpu = getattr(options, "compare_target_cpu", None)
    if compare_target_cpu and not options.compare_guest:
        raise RuntimeError("--compare-target-cpu requires --compare-guest")
    if compare_target_cpu and not options.build_in_guest:
        raise RuntimeError("--compare-target-cpu requires --build-in-guest")
    if compare_target_cpu and options.compare_candidate:
        raise RuntimeError("--compare-target-cpu cannot be combined with --compare-candidate")
    compare_allocator = getattr(options, "compare_allocator", None)
    if compare_allocator and not options.compare_guest:
        raise RuntimeError("--compare-allocator requires --compare-guest")
    if compare_allocator and not options.build_in_guest:
        raise RuntimeError("--compare-allocator requires --build-in-guest")
    if compare_allocator and (compare_target_cpu or options.compare_candidate):
        raise RuntimeError("--compare-allocator cannot be combined with another candidate binary")
    if not 0 <= options.compare_extra_units <= 4000 or (options.compare_extra_units and not options.compare_graph):
        raise RuntimeError("extra units require --compare-graph and a count from 0 to 4000")
    destination = options.output.resolve()
    if not is_state_child(destination) or destination.exists():
        raise RuntimeError("deployment output must be a new file in vm/state")
    if options.refresh_fixtures:
        scratch_need = 1024**3
        build_reserve = 1024**3
    elif options.linked:
        scratch_need = 3 * 1024**3 // 2
        build_reserve = 3 * 1024**3
    else:
        scratch_need = 9 * 1024**3
        build_reserve = 3 * 1024**3
    # Cargo may grow the build cache before the deploy overlay is staged.
    # Reserve for both phases first, then recheck the overlay headroom below.
    scratch_storage(minimum_free=scratch_need + build_reserve)
    targets = ["--example", "lab-fixture", "--example", "schedule-work", "--example", "pam-session"]
    if options.compare_guest:
        targets.extend(["--example", "compare-boot"])
    if not (
        options.refresh_fixtures
        or options.build_in_guest
        or options.install_packages
        or options.install_optional_packages
    ):
        targets.append("--bins")
    target = cargo_target()
    if options.build_in_guest:
        # Keep every Rust build in the guest. Besides avoiding host toolchain
        # differences, the benchmark helper examples share the guest package
        # build cache and are installed by guest-build.sh.
        pass
    elif options.rebuild_artix_package:
        for fixture in ("lab-fixture", "schedule-work", "pam-session"):
            path = target / "release" / "examples" / fixture
            if not path.is_file() or not os.access(path, os.X_OK):
                raise RuntimeError(
                    f"--rebuild-artix-package requires the prebuilt lab fixture {path}"
                )
    elif options.install_packages or options.install_optional_packages:
        # Saved package deployment reuses the installed guest fixture tools;
        # no host-side Rust artifacts are copied or needed for this operation.
        pass
    else:
        run(["cargo", "build", "--locked", "--release", "--target-dir", target, *targets])
    scratch = scratch_storage(minimum_free=scratch_need)
    with tempfile.TemporaryDirectory(
        prefix="deploy-", dir=scratch
    ) as temp:
        temp = Path(temp)
        seed = mkseed(temp, lambda stage: stage_deploy(stage, options, target / "release"))
        overlay = temp / "overlay.qcow2"
        run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", str(base), str(overlay)])
        args = guest_kernel(qemu(overlay, options.memory, options.cpus, seed=seed), "init=/usr/bin/bash", image=base)
        command = ("mkdir -p /run/seed; mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/seed && "
                   "cp /run/seed/guest-deploy.sh /run/guest-deploy.sh && umount /run/seed && bash /run/guest-deploy.sh")
        slow = options.build_in_guest or options.rebuild_artix_package or options.desktop_guest
        supervise(args, STATE / (destination.stem + "-deploy.serial"), max(options.timeout, 1800 if slow else 60),
                  inject=command, success="RYNIT_DEPLOY_COMPLETE", echo=options.verbose)
        candidate = overlay
        if not options.linked:
            candidate = temp / "image.qcow2"
            convert = ["qemu-img", "convert", "-O", "qcow2"]
            if options.compress:
                convert.append("-c")
            run([*convert, str(overlay), str(candidate)])
        run(["qemu-img", "check", str(candidate)])
        if candidate.stat().st_dev == destination.parent.stat().st_dev:
            candidate.rename(destination)
        else:
            partial = destination.with_name(f".{destination.name}.{os.getpid()}.partial")
            copy_sparse(candidate, partial)
            run(["qemu-img", "check", str(partial)])
            os.replace(partial, destination)
            directory_fd = os.open(destination.parent, os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
            try:
                os.fsync(directory_fd)
            finally:
                os.close(directory_fd)
        if slow:
            export_from_guest(destination, base,
                              packages=options.build_in_guest or options.rebuild_artix_package,
                              memory=options.memory, cpus=options.cpus,
                              timeout=max(options.timeout, 120), verbose=options.verbose,
                              package_names=guest_build_package_names(
                                  build_in_guest=options.build_in_guest,
                                  rebuild_artix_package=options.rebuild_artix_package,
                                  with_extras=options.with_extras,
                              ))
        else:
            # Fixture-only and binary-only deploys update the guest GRUB
            # menu and userspace files. Both preserve the kernel and initrd.
            inherited = boot_files(destination)
            inherited[0].parent.mkdir(parents=True, exist_ok=True)
            for src, dst in zip(ensure_boot_files(base), inherited):
                copy_file_atomic(src, dst)


def logging_test_scratch():
    return scratch_storage(
        minimum_free=2 * 1024**3,
        candidates=(STATE,),
    )


def test_logging(options, image):
    # The root-filesystem exhaustion phase can COW most of the guest disk.
    # Use only a scratch volume with a conservative free-space reserve; never
    # create a potentially large overlay on a nearly full workspace volume.
    scratch = logging_test_scratch()
    with tempfile.TemporaryDirectory(prefix="logging-test-", dir=scratch) as directory:
        directory = Path(directory)
        overlay = Path(directory) / "log-test.qcow2"
        run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", str(image.resolve()), str(overlay)])
        seed = mkseed(directory, lambda stage: shutil.copy2(ROOT / "vm/guest-logging.sh", stage))
        setup = guest_kernel(qemu(overlay, options.memory, options.cpus, seed=seed),
                             "init=/usr/bin/bash", image=image)
        command = ("mkdir -p /run/seed && mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/seed "
                   "&& install -m755 /run/seed/guest-logging.sh /usr/lib/rynit/guest-logging "
                   "&& umount /run/seed && sync && echo RYNIT_LOGGING_FIXTURE_SETUP_COMPLETE "
                   "&& exec /usr/lib/initcpio/busybox poweroff -f")
        supervise(setup, STATE / f"{image.stem}-logging-fixture-setup.serial", max(options.timeout, 60),
                  inject=command, success="RYNIT_LOGGING_FIXTURE_SETUP_COMPLETE", echo=options.verbose)
        for phase in ["first", "second"]:
            args = guest_kernel(qemu(overlay, options.memory, options.cpus), "init=/usr/bin/rynit", "rynit.target=logging.target", image=image)
            summary = supervise(args, STATE / f"{image.stem}-logging-{phase}.serial", options.timeout,
                                success=f"RYNIT_LOG_TEST_{phase.upper()}_COMPLETE", echo=options.verbose)
            if (summary.get("target") != "logging.target"
                    or "shutdown_synced_ms" not in summary
                    or summary.get("shutdown_forced") is not False
                    or summary.get("shutdown_root_read_only") is not True
                    or summary.get("managed_mounts_remaining") != 0
                    or summary.get("qemu_status") != 0):
                raise RuntimeError(f"logging test {phase} did not complete shutdown")
            print(json.dumps(summary, indent=2))


def test_provisioned_service(options, image, *, name, target, fixtures=()):
    with guest_test_artifacts(prefix=f"{name}-test-") as directory:
        overlay = directory / f"{name}.qcow2"
        run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", str(image.resolve()), str(overlay)])

        def stage(path):
            for phase in ("setup", "test"):
                shutil.copy2(ROOT / "vm" / f"guest-{name}-{phase}.sh", path)
            for fixture in fixtures:
                shutil.copy2(ROOT / "vm" / fixture, path)
            if name in ("dinit-migrate", "systemd-migrate"):
                shutil.copy2(cargo_target() / "release" / "rynit-migrate", path / "rynit-migrate")
            if name == "gaming":
                shutil.copy2(cargo_target() / "release" / "rynit-gaming", path / "rynit-gaming")
                shutil.copytree(ROOT / "services/gaming", path / "gaming-units")

        seed = mkseed(directory, stage)
        extra_drives = []
        if name == "luks":
            crypt_disk = directory / "crypt.raw"
            with crypt_disk.open("xb") as stream:
                stream.truncate(96 * 1024 * 1024)
            swap_disk = directory / "crypt-swap.raw"
            with swap_disk.open("xb") as stream:
                stream.truncate(32 * 1024 * 1024)
            linear_disk = directory / "crypt-linear.raw"
            with linear_disk.open("xb") as stream:
                stream.truncate(96 * 1024 * 1024)
            extra_drives = [
                "-drive", f"if=virtio,format=raw,file={crypt_disk},cache=none",
                "-drive", f"if=virtio,format=raw,file={swap_disk},cache=none",
                "-drive", f"if=virtio,format=raw,file={linear_disk},cache=none",
            ]
        args = guest_kernel(qemu(overlay, options.memory, options.cpus, seed=seed) + extra_drives,
                            "init=/usr/bin/bash", image=image)
        prepare = ("mkdir -p /run/seed && mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/seed "
                   f"&& bash /run/seed/guest-{name}-setup.sh")
        marker_name = name.upper().replace("-", "_")
        timeout = provisioned_service_timeout(name, options.timeout)
        supervise(args, STATE / f"{image.stem}-{name}-setup.serial", timeout,
                  inject=prepare, success=f"RYNIT_{marker_name}_SETUP_COMPLETE", echo=options.verbose)
        phases = [("test", "init=/usr/bin/rynit", "", f"RYNIT_{marker_name}_TEST_COMPLETE")]
        if name == "caps":
            phases.append(("limited", "init=/usr/lib/rynit/guest-caps-limited-init",
                           " rynit.caps_missing=1", "RYNIT_CAPS_LIMITED_COMPLETE"))
        if name == "namespace":
            phases = [("test", "init=/usr/bin/rynit", " rynit.graph=compiled", "RYNIT_NAMESPACE_TEST_COMPLETE")]
        if name == "luks":
            phases = [(
                "test",
                "init=/usr/bin/rynit",
                " rynit.graph=compiled rynit.fstab=native rynit.crypttab=native"
                " rynit.concurrency=adaptive",
                "RYNIT_LUKS_TEST_COMPLETE",
            )]
        if name == "launch":
            modes = (options.launch_mode,) if options.launch_mode else ("sync", "async")
            phases = [(mode, "init=/usr/bin/rynit", f" rynit.launch={mode}", "RYNIT_LAUNCH_TEST_COMPLETE")
                      for mode in modes]
        if name == "graph":
            phases = [(phase, "init=/usr/bin/rynit", f" rynit.graph=compiled rynit.fstab=native rynit.graph_lab={phase}",
                       f"RYNIT_GRAPH_{phase.upper()}_COMPLETE") for phase in ("fresh", "stale", "corrupt")]
        for phase, init, extra, marker in phases:
            if name == "gaming" and os.environ.get("RYNIT_LAB_ACCEL") == "tcg":
                extra += " lab.gaming_tcg=1"
            if options.launch_mode and name != "launch":
                extra += f" rynit.launch={options.launch_mode}"
            target_arg = "" if name == "graph" else f"rynit.target={target}"
            args = guest_kernel(qemu(overlay, options.memory, options.cpus, snapshot=name == "caps",
                                     seed=seed if name == "luks" else None) + extra_drives,
                                init, f"{target_arg}{extra}", image=image)
            log = STATE / f"{image.stem}-{name}-{phase}.serial"
            success = marker
            if name == "endurance":
                # The final service-log line can be truncated when poweroff
                # starts. Sample 60 proves the workload reached its last
                # measurement; clean QEMU shutdown and the log audit below
                # verify that it then completed successfully.
                success = lambda line: line.startswith("RYNIT_ENDURANCE_SAMPLE sample=60")
            elif name == "memprofile":
                success = "RYNIT_PID1_MAP_COMPLETE"
            report = supervise(
                args, log, timeout, success=success,
                success_reply="continue\n" if name == "memprofile" else None,
                echo=options.verbose,
            )
            if (report.get("target") != target
                    or report.get("shutdown_forced") is not False
                    or report.get("shutdown_root_read_only") is not True
                    or report.get("managed_mounts_remaining") != 0):
                raise RuntimeError(f"{name} {phase} did not reach {target} and shut down cleanly")
            if name == "reload":
                report.update(verify_reload_config_recovery(log.read_bytes()))
            if name == "zram":
                serial = log.read_bytes()
                if b"RYNIT_SWAP_SHUTDOWN managed_remaining=0" not in serial.splitlines():
                    raise RuntimeError("ZRAM test did not release its managed swap area")
                if parse_reexec_zram_state(serial) is None:
                    raise RuntimeError("ZRAM test did not preserve the active swap and pageout across PID 1 re-exec")
            if name == "swapfile":
                serial = log.read_bytes()
                if b"RYNIT_SWAP_SHUTDOWN managed_remaining=0" not in serial.splitlines():
                    raise RuntimeError("swapfile test did not release its managed swap area")
                if parse_reexec_swapfile_state(serial) is None:
                    raise RuntimeError("swapfile test did not preserve active swap and pageout across PID 1 re-exec")
            if name == "luks":
                console = log.read_bytes()
                if (b"RYNIT_GRAPH_SOURCE compiled" not in console
                        or b"concurrency=adaptive" not in console
                        or b"RYNIT_PSI_READERS_PRESENT cpu=1 memory=1" not in console
                        or b"RYNIT_REEXEC_ADAPTIVE_PRESSURE_SUCCESS cpu_reader=1 memory_reader=1" not in console
                        or b"RYNIT_REEXEC_DM_STACK_SUCCESS pid1_same=1 crypt_mapping_same=1 linear_mapping_same=1 mount_same=1 service_same=1 log_same=1 data_same=1" not in console
                        or b"RYNIT_DM_LINEAR_HOTPLUG_RECOVERY_VERIFIED" not in console
                        or b"RYNIT_CRYPT_SHUTDOWN managed_remaining=0" not in console
                        or b"RYNIT_SWAP_SHUTDOWN managed_remaining=0" not in console):
                    raise RuntimeError(
                        "LUKS test did not preserve the stacked dm-crypt/dm-linear identity "
                        "and adaptive pressure, recover hotplug, or close every mapping and swap"
                    )
            if name == "namespace":
                console = log.read_bytes()
                if b"RYNIT_GRAPH_SOURCE compiled" not in console or b"RYNIT_NAMESPACE_PROPAGATION_BOTH_DIRECTIONS" not in console:
                    raise RuntimeError("namespace test did not verify the compiled graph and mount propagation")
                timings = re.findall(rb"^RYNIT_NAMESPACE_LATENCY pair=(\d+) plain_ns=(\d+) isolated_ns=(\d+)\r*$", console, re.MULTILINE)
                if [int(row[0]) for row in timings] != list(range(1, 31)) or any(
                    not (int(plain) > 0 and int(isolated) > 0) for _, plain, isolated in timings
                ):
                    raise RuntimeError("namespace test did not capture 30 complete launch pairs")
            if name == "sdlisten":
                timings = re.findall(rb"^RYNIT_SDLISTEN_LATENCY pair=(\d+) native_ns=(\d+) compat_ns=(\d+)\r*$",
                                     log.read_bytes(), re.MULTILINE)
                if [int(row[0]) for row in timings] != list(range(1, 31)) or any(
                    not (int(native) > 0 and int(compat) > 0) for _, native, compat in timings
                ):
                    raise RuntimeError("socket adapter test did not capture 30 complete launch pairs")
            if name == "graph":
                console = log.read_bytes().split(b"RYNIT_READY target=graph-lab.target", 1)[0]
                expected = {"fresh": b"RYNIT_GRAPH_SOURCE compiled", "stale": b"cache is stale",
                            "corrupt": b"cache checksum mismatch"}[phase]
                if expected not in console or (phase != "fresh" and b"RYNIT_GRAPH_SOURCE compiled" in console):
                    raise RuntimeError(f"graph {phase} did not use the expected configuration source")
                if phase == "fresh" and log.read_bytes().count(
                    b"RYNIT_GRAPH_BEFORE_ORDER_SUCCESS no_pull=1 ordering=1"
                ) != 1:
                    raise RuntimeError("graph fresh did not verify Before ordering and non-pulling semantics")
            if name == "endurance":
                console = log.read_text(errors="replace")
                report.update(verify_endurance_samples(console))
                if "RYNIT_ENDURANCE_TEST_FAILED" in console:
                    raise RuntimeError("guest endurance assertions reported a failure")
                if report.get("qemu_status") != 0 or report.get("shutdown_root_read_only") is not True:
                    raise RuntimeError("endurance run did not complete orderly poweroff")
            if name == "memprofile":
                console = log.read_text(errors="replace")
                if "RYNIT_PID1_MAP_COMPLETE" not in console:
                    raise RuntimeError("PID 1 memory profile did not finish its serial handoff")
                report.update(verify_memory_profile(console))
            if name == "gaming":
                update_gaming_report(log, report)
        if name == "gamemode":
            recovery_log = STATE / f"{image.stem}-gamemode-dinit-test.serial"
            recovery = supervise(
                qemu(overlay, options.memory, options.cpus, snapshot=True),
                recovery_log,
                options.timeout,
                select_dinit=True,
                success="DINIT_RECOVERY_READY",
                stop_at=lambda times: "success_ms" in times and "console_login_ms" in times,
                echo=options.verbose,
            )
            if recovery.get("qemu_status") != 0 or "console_login_ms" not in recovery:
                raise RuntimeError("GameMode test image did not reach Dinit recovery login")
            print(json.dumps({"dinit_recovery": recovery}, indent=2))
        print(json.dumps(report, indent=2))


def test_clone3(options, image):
    """Boot a freshly built PID 1 binary and exercise clone3 launch paths."""
    image = Path(image).resolve()
    if not image.is_file() or not is_state_child(image):
        raise RuntimeError("clone3 test image must exist directly in the Games2 VM state")

    run(["cargo", "build", "--offline", "--locked", "-p", "rynit", "--bin", "rynit",
         "--features", "vm-clone3-trace"])
    binary = cargo_target() / "debug" / "rynit"
    if not binary.is_file():
        raise RuntimeError(f"debug PID 1 build was not produced at {binary}")

    target = "clone3-lab.target"
    with guest_test_artifacts(prefix="clone3-test-") as directory:
        overlay = directory / "clone3.qcow2"
        primitive = directory / "clone3-primitive"
        run(["rustc", "--edition=2024", "-O", "-C", "debuginfo=0",
             "-C", "target-feature=+crt-static",
             str(ROOT / "benchmarks/clone3_primitive.rs"), "-o", str(primitive)])
        run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2",
             "-b", str(image), str(overlay)])

        def stage(path):
            shutil.copy2(binary, path / "rynit")
            shutil.copy2(primitive, path / "clone3-primitive")
            shutil.copy2(ROOT / "vm/guest-clone3-setup.sh", path)
            shutil.copy2(ROOT / "vm/guest-clone3-verify.sh", path)

        seed = mkseed(directory, stage)
        args = guest_kernel(
            qemu(overlay, options.memory, options.cpus, seed=seed),
            "init=/usr/bin/bash",
            f"rynit.target={target}",
            image=image,
        )
        prepare = (
            "mkdir -p /run/seed && "
            "mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/seed && "
            "install -m 0755 /run/seed/rynit /run/rynit-clone3 && "
            "install -m 0755 /run/seed/clone3-primitive /run/clone3-primitive && "
            "cp /run/seed/guest-clone3-setup.sh /run/guest-clone3-setup.sh && "
            "cp /run/seed/guest-clone3-verify.sh /run/guest-clone3-verify.sh && "
            "source /run/guest-clone3-setup.sh"
        )
        serial = STATE / f"{image.stem}-clone3-test.serial"
        report = supervise(
            args,
            serial,
            options.timeout,
            inject=prepare,
            success=lambda line: bool((match := READY.match(line)) and match.group(2) == target),
            echo=options.verbose,
        )
        captured = serial.read_text(errors="replace")
        primitive_result = parse_clone3_benchmark(captured)
        if (
            report.get("target") != target
            or report.get("shutdown_forced") is not False
            or report.get("shutdown_root_read_only") is not True
            or report.get("managed_mounts_remaining") != 0
            or report.get("qemu_status") != 0
            or "RYNIT_VM_CLONE3_ATOMIC_PIDFD" not in captured
            or "RYNIT_CLONE3_SERVICES_LIVE simple_pid=" not in captured
            or primitive_result["pairs"] != 30
            or primitive_result["iterations_per_mode"] != 1000
        ):
            raise RuntimeError("fresh PID 1 did not prove clone3 pidfd selection, validate launches and benchmark 30 paired samples")
        report["clone3_primitive"] = primitive_result
        serial.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
        csv_path = serial.with_suffix(".clone3.csv")
        csv_path.write_text(clone3_benchmark_csv(captured))

        recovery_log = STATE / f"{image.stem}-clone3-dinit-test.serial"
        recovery = supervise(
            qemu(overlay, options.memory, options.cpus, snapshot=True),
            recovery_log,
            max(options.timeout, 240),
            select_dinit=True,
            success="DINIT_RECOVERY_READY",
            stop_at=lambda times: "success_ms" in times and "console_login_ms" in times,
            echo=options.verbose,
        )
        if recovery.get("qemu_status") != 0 or "console_login_ms" not in recovery:
            raise RuntimeError("clone3 test image did not reach Dinit recovery login")
        recovery_log.with_suffix(".json").write_text(json.dumps(recovery, indent=2) + "\n")
        print(json.dumps({"rynit": report, "dinit_recovery": recovery}, indent=2))


def clone3_benchmark_record(line, marker):
    index = line.find(marker)
    return None if index < 0 else line[index:]


def parse_clone3_benchmark(console):
    text = ANSI.sub(b"", console.encode() if isinstance(console, str) else console).decode(errors="replace")
    lines = [line.strip() for line in text.replace("\r", "").splitlines()]
    begins = [
        (index, record)
        for index, line in enumerate(lines)
        if (record := clone3_benchmark_record(line, "RYNIT_CLONE3_BENCH_BEGIN ")) is not None
    ]
    ends = [index for index, line in enumerate(lines) if "RYNIT_CLONE3_BENCH_END" in line]
    if len(begins) != 1 or len(ends) != 1 or ends[0] <= begins[0][0]:
        raise ValueError("clone3 benchmark needs one ordered begin/end record")
    begin_index, begin_record = begins[0]
    header = re.fullmatch(r"RYNIT_CLONE3_BENCH_BEGIN pairs=(\d+) iterations=(\d+)", begin_record)
    if header is None:
        raise ValueError("clone3 benchmark configuration record is malformed")
    pair_count, iterations = map(int, header.groups())
    if not 1 <= pair_count <= 1000 or not 1 <= iterations <= 100_000:
        raise ValueError("clone3 benchmark configuration is outside supported bounds")
    pattern = re.compile(
        r"RYNIT_CLONE3_BENCH_SAMPLE pair=(\d+) first=(clone3|fork_pidfd_open) "
        r"clone3_ns=(\d+) fork_pidfd_open_ns=(\d+)"
    )
    rows = []
    for line in lines[begin_index + 1:ends[0]]:
        record = clone3_benchmark_record(line, "RYNIT_CLONE3_BENCH_SAMPLE ")
        if record is None:
            continue
        match = pattern.fullmatch(record)
        if match is None:
            raise ValueError("clone3 benchmark contains a malformed or interleaved sample")
        pair, first, clone3_ns, fork_ns = match.groups()
        rows.append({
            "pair": int(pair), "first": first,
            "clone3_ns_per_spawn": int(clone3_ns),
            "fork_pidfd_open_ns_per_spawn": int(fork_ns),
        })
    if [row["pair"] for row in rows] != list(range(1, pair_count + 1)):
        raise ValueError("clone3 benchmark sample count or pair ordering is invalid")
    if any(
        row["first"] != ("clone3" if row["pair"] % 2 else "fork_pidfd_open")
        or row["clone3_ns_per_spawn"] <= 0
        or row["fork_pidfd_open_ns_per_spawn"] <= 0
        for row in rows
    ):
        raise ValueError("clone3 benchmark sample order or duration is invalid")

    def describe(values):
        ordered = sorted(values)
        count = len(ordered)
        result = {
            "n": count, "median": statistics.median(ordered),
            "mean": statistics.mean(ordered), "minimum": ordered[0],
            "maximum": ordered[-1],
            "standard_deviation": statistics.stdev(ordered) if count > 1 else None,
        }
        if count >= 20:
            result["p95"] = ordered[(95 * count + 99) // 100 - 1]
        if count >= 100:
            result["p99"] = ordered[(99 * count + 99) // 100 - 1]
        return result

    differences = [row["clone3_ns_per_spawn"] - row["fork_pidfd_open_ns_per_spawn"] for row in rows]
    ordered = sorted(differences)
    interval = None
    tail = 0
    for rank in range(len(ordered) // 2):
        tail += comb(len(ordered), rank)
        if 40 * tail > 2 ** len(ordered):
            break
        interval = [ordered[rank], ordered[-rank - 1]]
    return {
        "pairs": pair_count,
        "iterations_per_mode": iterations,
        "clone3_ns_per_spawn": describe([row["clone3_ns_per_spawn"] for row in rows]),
        "fork_pidfd_open_ns_per_spawn": describe([row["fork_pidfd_open_ns_per_spawn"] for row in rows]),
        "paired_clone3_minus_fork_pidfd_open_ns": {
            **describe(differences),
            "first_lower": sum(value < 0 for value in differences),
            "equal": sum(value == 0 for value in differences),
            "first_higher": sum(value > 0 for value in differences),
            "median_rank_interval_95": interval,
        },
    }


def clone3_benchmark_csv(console):
    text = ANSI.sub(b"", console.encode() if isinstance(console, str) else console).decode(errors="replace")
    lines = [line.strip() for line in text.replace("\r", "").splitlines()]
    begin = next(index for index, line in enumerate(lines) if "RYNIT_CLONE3_BENCH_BEGIN " in line)
    end = next(index for index, line in enumerate(lines) if "RYNIT_CLONE3_BENCH_END" in line)
    result = ["pair,first,clone3_ns_per_spawn,fork_pidfd_open_ns_per_spawn"]
    for line in lines[begin + 1:end]:
        record = clone3_benchmark_record(line, "RYNIT_CLONE3_BENCH_SAMPLE ")
        if record is None:
            continue
        match = re.fullmatch(
            r"RYNIT_CLONE3_BENCH_SAMPLE pair=(\d+) first=(clone3|fork_pidfd_open) "
            r"clone3_ns=(\d+) fork_pidfd_open_ns=(\d+)", record
        )
        if match:
            result.append(",".join(match.groups()))
    return "\n".join(result) + "\n"


def test_activation(options, image, *drives):
    target = f"{options.kind}-lab.target"
    args = qemu(image, options.memory, options.cpus, snapshot=True)
    for drive in drives:
        args += ["-drive", f"if=virtio,format=raw,file={drive},cache=none"]
    init = "init=/usr/lib/rynit/guest-fstab-setup" if options.kind == "fstab" else "init=/usr/bin/rynit"
    fstab = " rynit.fstab=native" if options.kind == "fstab" else ""
    launch = f" rynit.launch={options.launch_mode}" if options.launch_mode else ""
    pressure = " rynit.scheduler-pressure=memory" if options.kind == "restart-policies" else ""
    args = guest_kernel(args, init, f"rynit.target={target}{fstab}{launch}{pressure}", image=image)
    serial = STATE / f"{image.stem}-{options.kind}-test.serial"
    marker = options.kind.upper().replace("-", "_")
    report = supervise(args, serial, options.timeout, success=f"RYNIT_{marker}_TEST_COMPLETE", echo=options.verbose)
    if report.get("target") != target or "shutdown_synced_ms" not in report:
        raise RuntimeError(f"{options.kind} suite did not reach readiness and complete shutdown")
    if options.kind == "fstab" and b"RYNIT_SWAP_SHUTDOWN managed_remaining=0" not in serial.read_bytes().splitlines():
        raise RuntimeError("fstab suite did not release its managed swap areas")
    if options.kind in ("mount", "automount", "fstab", "artix", "session") and (
        report.get("managed_mounts_remaining") != 0
        or not report["shutdown_root_read_only"]
        or report["shutdown_forced"]
    ):
        raise RuntimeError(f"{options.kind} suite did not complete an orderly unmount of all managed filesystems")
    if options.kind == "restart-policies":
        report["restart_storm"] = verify_restart_storm(serial.read_bytes())
    print(json.dumps(report, indent=2))


def test_dinit_marker_failure(options, image):
    with tempfile.TemporaryDirectory(prefix="recovery-test-", dir=STATE) as directory:
        overlay = Path(directory) / "fault.qcow2"
        run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", str(image.resolve()), str(overlay)])
        args = guest_kernel(qemu(overlay, options.memory, options.cpus), "init=/usr/bin/bash", image=image)
        command = ("set -Ee; test \"$(cat /sys/class/dmi/id/product_name)\" = RynitLab; "
                   "test \"$(blkid -s LABEL -o value /dev/vda1)\" = RYNIT_ARTIX; "
                   "grep -Fx 'waits-for = rynit-recovery-marker' /etc/dinit.d/rynit-recovery-console; "
                   "sed -i 's@^command = .*@command = /usr/lib/rynit/missing-recovery-marker@' /etc/dinit.d/rynit-recovery-marker; "
                   "grep -Fx 'command = /usr/lib/rynit/missing-recovery-marker' /etc/dinit.d/rynit-recovery-marker; "
                   "sync; echo RYNIT_RECOVERY_FAULT_INJECTED; exec /usr/lib/initcpio/busybox poweroff -f")
        supervise(args, STATE / f"{image.stem}-dinit-fault-setup.serial", options.timeout,
                  inject=command, success="RYNIT_RECOVERY_FAULT_INJECTED", echo=options.verbose)
        args = qemu(overlay, options.memory, options.cpus, snapshot=True)
        serial = STATE / f"{image.stem}-dinit-marker-failure.serial"
        report = supervise(args, serial, options.timeout, select_dinit=True,
                           stop_at=lambda times: "console_login_ms" in times, echo=options.verbose)
        if "DINIT_RECOVERY_READY" in serial.read_text(errors="replace"):
            raise RuntimeError("the deliberately missing marker unexpectedly ran")
        print(json.dumps(report, indent=2))


def test_reexec(options, *, fail_exec=False, fail_restore=False, multi_service=False, notify_service=False, child_exit=False, handoff_fault=None):
    image = options.image or IMAGE
    if handoff_fault not in (None, "manifest", "version"):
        raise ValueError("unsupported re-exec handoff fault")
    target = (
        "reexec-notify.target"
        if notify_service
        else "reexec-multi.target"
        if multi_service
        else "reexec-live.target"
    )
    extra = f"rynit.target={target} rynit.vm-reexec-test=1"
    if options.kind == "reexec-config-race":
        extra += " rynit.vm-reexec-config-race=1"
    full_run = options.kind == "reexec-full-run"
    if full_run:
        extra += " rynit.vm-reexec-full-run=1"
    if child_exit:
        extra += " rynit.vm-reexec-child-exit=1"
    if fail_exec:
        extra += " rynit.vm-reexec-fail-exec=1"
    if fail_restore:
        extra += " rynit.vm-reexec-fail-restore=1"
        if notify_service:
            extra += " rynit.vm-reexec-late=1"
    if handoff_fault:
        extra += f" rynit.vm-reexec-handoff-fault={handoff_fault}"
    args = guest_kernel(
        qemu(image, options.memory, options.cpus, snapshot=True),
        "init=/usr/bin/rynit",
        extra,
        image=image,
    )
    serial_name = (
        f"{image.stem}-reexec-handoff-{handoff_fault}-{time.time_ns()}.serial"
        if handoff_fault
        else f"{image.stem}-reexec-test.serial"
    )
    serial = STATE / serial_name
    complete_marker = (
        "RYNIT_REEXEC_CHILD_EXIT_RECOVERED"
        if child_exit
        else "RYNIT_REEXEC_ROLLBACK_TEST_COMPLETE"
        if fail_restore or handoff_fault
        else "RYNIT_REEXEC_FAILURE_TEST_COMPLETE"
        if fail_exec
        else "RYNIT_REEXEC_TEST_COMPLETE"
    )
    success_marker = (
        parse_reexec_child_exit_recovered if child_exit else complete_marker
    )
    report = supervise(
        args,
        serial,
        max(options.timeout, 30),
        success=success_marker,
        echo=options.verbose,
    )
    captured = serial.read_text(errors="replace")
    if options.kind == "reexec-config-race" and "RYNIT_REEXEC_CONFIG_PRESERVED invalid_rejected=1 reload_ok=1" not in captured:
        raise RuntimeError("missing configuration race evidence")
    full_run_state = parse_reexec_full_run_state(captured) if full_run else True
    if fail_restore:
        stage = "before commit" if notify_service else "after descriptor adoption"
        if captured.count(f"VM-injected manager restore failure {stage}") != 1:
            raise RuntimeError(f"expected exactly one restore failure {stage}")
    if handoff_fault:
        expected_error = (
            "reserved manifest fields are nonzero"
            if handoff_fault == "manifest"
            else "unsupported complete handoff version"
        )
        if (captured.count(f"replacement startup failed ({expected_error})") != 1
                or parse_reexec_handoff_fault_rejected(captured, handoff_fault) is None
                or parse_reexec_rollback_state(captured) is None):
            raise RuntimeError(
                f"{handoff_fault} corruption was not rejected with an intact previous manager"
            )
    identity = (
        parse_reexec_child_exit_recovered(captured)
        if child_exit
        else parse_reexec_rollback_recovered(captured)
        if fail_restore or handoff_fault
        else parse_reexec_failure_recovered(captured)
        if fail_exec
        else parse_reexec_identity(captured)
    )
    multi_identity = parse_reexec_multi_identity(captured) if multi_service else True
    notify_identity = parse_reexec_notify_identity(captured) if notify_service else True
    forking_identity = parse_reexec_forking_identity(captured) if notify_service else True
    timer_state = parse_reexec_timer_state(captured) if notify_service else True
    if (
        identity is None
        or multi_identity is None
        or notify_identity is None
        or forking_identity is None
        or timer_state is None
        or full_run_state is None
        or "RYNIT_REEXEC_TEST_FAILED" in captured
        or report.get("target") != target
        or report.get("shutdown_forced") is not False
        or report.get("shutdown_root_read_only") is not True
        or report.get("managed_mounts_remaining") != 0
        or report.get("qemu_status") != 0
    ):
        if child_exit:
            raise RuntimeError(
                "child exit during the re-exec barrier was not rejected with the old manager and an empty service group recovered"
            )
        if handoff_fault:
            raise RuntimeError(
                f"malformed {handoff_fault} handoff was not rejected with service and manager continuity"
            )
        if fail_restore:
            raise RuntimeError(
                "failed replacement restore did not re-enter the previous PID 1 image with service/log continuity"
            )
        if fail_exec:
            raise RuntimeError(
                "failed exec did not restore the old manager and preserve service/log continuity"
            )
        if multi_service:
            raise RuntimeError(
                "multiple service process/log identities and clean re-execution were not verified"
            )
        if notify_service:
            raise RuntimeError(
                "notification, watchdog, forking-daemon and timer continuity with clean re-execution were not verified"
            )
        if full_run:
            raise RuntimeError(
                "PID 1 did not re-exec with /run at ENOSPC and restore its original capacity"
            )
        raise RuntimeError("service process/log continuity and clean re-execution were not verified")
    if full_run:
        report["full_run_tmpfs"] = {
            "filled_bytes": full_run_state[0],
            "configured_limit_bytes": full_run_state[1],
            "original_size_bytes": full_run_state[2],
            "restored_size_bytes": full_run_state[3],
            "reexec_kept_pid1_and_service_identity": identity is not None,
        }
    if child_exit:
        report["child_exit_recovery"] = True
    if handoff_fault:
        report["handoff_fault"] = handoff_fault
    serial.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))


def test_panic_recovery(options):
    image = options.image or IMAGE
    args = guest_kernel(
        qemu(image, options.memory, options.cpus, snapshot=True),
        "init=/usr/bin/bash",
        image=image,
    )
    password = "rynit-panic-test"
    command = (
        "set -e; "
        f"printf 'root:{password}\\n' | chpasswd; "
        "printf '%s\\n' '#!/bin/sh' 'echo RYNIT_PANIC_RECOVERY_AUTHENTICATED' "
        "'/usr/lib/initcpio/busybox poweroff -f' > /root/rynit-recovery-shell; "
        "chmod 700 /root/rynit-recovery-shell; "
        "RYNIT_VM_TEST_PANIC=1 SUSHELL=/root/rynit-recovery-shell exec /usr/bin/rynit"
    )
    serial = STATE / f"{image.stem}-panic-recovery-test.serial"
    report = supervise(
        args,
        serial,
        max(options.timeout, 60),
        inject=command,
        success=lambda line: "Enter root password for system maintenance" in line,
        success_reply=f"{password}\n",
        # sulogin prints the prompt before switching the tty with TCSAFLUSH.
        success_reply_delay=0.25,
        echo=options.verbose,
    )
    captured = serial.read_text(errors="replace")
    if (
        "rynit: panic in manager; entering authenticated emergency recovery" not in captured
        or "RYNIT_PANIC_RECOVERY_AUTHENTICATED" not in captured
        or report.get("qemu_status") != 0
    ):
        raise RuntimeError("PID 1 did not catch the injected panic and enter authenticated recovery")
    print(json.dumps(report, indent=2))


def test_reexec_calendar(options):
    image = options.image or IMAGE
    target = "reexec-calendar.target"
    args = guest_kernel(
        qemu(image, options.memory, options.cpus, snapshot=True),
        "init=/usr/bin/rynit",
        f"rynit.target={target}",
        image=image,
    )
    serial = STATE / f"{image.stem}-reexec-calendar-{time.time_ns() % 1_000_000_000:09d}.serial"
    try:
        report = supervise(
            args,
            serial,
            max(options.timeout, 45),
            success=lambda line: line.startswith("RYNIT_REEXEC_CALENDAR_SUCCESS "),
            echo=options.verbose,
        )
    except RuntimeError as error:
        captured = serial.read_text(errors="replace")
        failure = next(
            (line.strip() for line in captured.splitlines() if line.startswith("RYNIT_REEXEC_CALENDAR_FAILED ")),
            None,
        )
        if failure is not None:
            raise RuntimeError(f"guest reported {failure}; {error}") from error
        raise
    captured = serial.read_text(errors="replace")
    calendar_state = parse_reexec_calendar_state(captured)
    if (
        calendar_state is None
        or "RYNIT_REEXEC_CALENDAR_FAILED" in captured
        or report.get("target") != target
        or report.get("shutdown_forced") is not False
        or report.get("shutdown_root_read_only") is not True
        or report.get("managed_mounts_remaining") != 0
        or report.get("qemu_status") != 0
    ):
        raise RuntimeError(
            "persistent calendar timer deadline and stamp did not survive PID 1 re-execution"
        )
    report.update(
        calendar_remaining_before_ms=calendar_state[0],
        calendar_remaining_after_ms=calendar_state[1],
        calendar_handoff_elapsed_ms=calendar_state[2],
        persistent_stamp_before_ns=calendar_state[3],
        persistent_stamp_after_ns=calendar_state[4],
        calendar_fired=calendar_state[5],
    )
    print(json.dumps(report, indent=2))


def test_reexec_path(options):
    image = options.image or IMAGE
    target = "reexec-path.target"
    args = guest_kernel(
        qemu(image, options.memory, options.cpus, snapshot=True),
        "init=/usr/bin/rynit",
        f"rynit.target={target}",
        image=image,
    )
    serial = STATE / f"{image.stem}-reexec-path-test.serial"
    try:
        report = supervise(
            args,
            serial,
            max(options.timeout, 45),
            success=lambda line: line.startswith("RYNIT_REEXEC_PATH_SUCCESS "),
            echo=options.verbose,
        )
    except RuntimeError as error:
        captured = serial.read_text(errors="replace")
        failure = next(
            (
                line.strip()
                for line in captured.splitlines()
                if line.startswith("RYNIT_REEXEC_PATH_FAILED ")
            ),
            None,
        )
        if failure is not None:
            raise RuntimeError(f"guest reported {failure}; {error}") from error
        raise
    captured = serial.read_text(errors="replace")
    path_state = parse_reexec_path_state(captured)
    if (
        path_state is None
        or "RYNIT_REEXEC_PATH_FAILED" in captured
        or report.get("target") != target
        or report.get("shutdown_forced") is not False
        or report.get("shutdown_root_read_only") is not True
        or report.get("managed_mounts_remaining") != 0
        or report.get("qemu_status") != 0
    ):
        raise RuntimeError(
            "path watches and pinned subjects did not survive PID 1 re-execution"
        )
    report.update(
        pid1_identity_preserved=bool(path_state[0]),
        path_exists_fired=bool(path_state[1]),
        path_modified_fired=bool(path_state[2]),
        path_exists_glob_fired=bool(path_state[3]),
        directory_not_empty_fired=bool(path_state[4]),
    )
    serial.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))


def test_reexec_socket(options):
    image = options.image or IMAGE
    target = "reexec-socket.target"
    args = guest_kernel(
        qemu(image, options.memory, options.cpus, snapshot=True),
        "init=/usr/bin/rynit",
        f"rynit.target={target}",
        image=image,
    )
    serial = STATE / f"{image.stem}-reexec-socket-test.serial"
    try:
        report = supervise(
            args,
            serial,
            max(options.timeout, 45),
            success=lambda line: line.startswith("RYNIT_REEXEC_SOCKET_SUCCESS "),
            echo=options.verbose,
        )
    except RuntimeError as error:
        captured = serial.read_text(errors="replace")
        failure = next(
            (
                line.strip()
                for line in captured.splitlines()
                if line.startswith("RYNIT_REEXEC_SOCKET_FAILED ")
            ),
            None,
        )
        if failure is not None:
            raise RuntimeError(f"guest reported {failure}; {error}") from error
        raise
    captured = serial.read_text(errors="replace")
    socket_state = parse_reexec_socket_state(captured)
    if (
        socket_state != (1, 1, 1, 1)
        or "RYNIT_REEXEC_SOCKET_FAILED" in captured
        or report.get("target") != target
        or report.get("shutdown_forced") is not False
        or report.get("shutdown_root_read_only") is not True
        or report.get("managed_mounts_remaining") != 0
        or report.get("qemu_status") != 0
    ):
        raise RuntimeError(
            "socket listener, accepted queue, or datagram service did not survive PID 1 re-execution"
        )
    report.update(
        pid1_identity_preserved=True,
        socket_activation_reply_received=True,
        accepted_connection_queue_restored=True,
        datagram_activation_reply_received=True,
    )
    serial.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))


def test_reexec_automount(options):
    image = options.image or IMAGE
    target = "reexec-automount.target"
    args = guest_kernel(
        qemu(image, options.memory, options.cpus, snapshot=True),
        "init=/usr/bin/rynit",
        f"rynit.target={target}",
        image=image,
    )
    serial = STATE / f"{image.stem}-reexec-automount-test.serial"
    try:
        report = supervise(
            args,
            serial,
            max(options.timeout, 45),
            success=lambda line: line.startswith("RYNIT_REEXEC_AUTOMOUNT_SUCCESS "),
            echo=options.verbose,
        )
    except RuntimeError as error:
        captured = serial.read_text(errors="replace")
        failure = next(
            (
                line.strip()
                for line in captured.splitlines()
                if line.startswith("RYNIT_REEXEC_AUTOMOUNT_FAILED ")
            ),
            None,
        )
        if failure is not None:
            raise RuntimeError(f"guest reported {failure}; {error}") from error
        raise
    captured = serial.read_text(errors="replace")
    automount_state = parse_reexec_automount_state(captured)
    if (
        automount_state != (1, 1, 1)
        or "RYNIT_REEXEC_AUTOMOUNT_FAILED" in captured
        or report.get("target") != target
        or report.get("shutdown_forced") is not False
        or report.get("shutdown_root_read_only") is not True
        or report.get("managed_mounts_remaining") != 0
        or report.get("qemu_status") != 0
    ):
        raise RuntimeError(
            "idle autofs activation did not survive PID 1 re-execution"
        )
    report.update(
        pid1_identity_preserved=True,
        automount_restored=True,
        backing_mount_activated=True,
    )
    serial.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))


def test_reexec_mount(options):
    image = options.image or IMAGE
    target = "reexec-mount.target"
    args = guest_kernel(
        qemu(image, options.memory, options.cpus, snapshot=True),
        "init=/usr/bin/rynit",
        f"rynit.target={target}",
        image=image,
    )
    serial = STATE / f"{image.stem}-reexec-mount-test.serial"
    try:
        report = supervise(
            args,
            serial,
            max(options.timeout, 45),
            success=lambda line: line.startswith("RYNIT_REEXEC_MOUNT_SUCCESS "),
            echo=options.verbose,
        )
    except RuntimeError as error:
        captured = serial.read_text(errors="replace")
        failure = next(
            (
                line.strip()
                for line in captured.splitlines()
                if line.startswith("RYNIT_REEXEC_MOUNT_FAILED ")
            ),
            None,
        )
        if failure is not None:
            raise RuntimeError(f"guest reported {failure}; {error}") from error
        raise
    captured = serial.read_text(errors="replace")
    mount_state = parse_reexec_mount_state(captured)
    if (
        mount_state != (1, 1, 1, 1, 1)
        or "RYNIT_REEXEC_MOUNT_FAILED" in captured
        or report.get("target") != target
        or report.get("shutdown_forced") is not False
        or report.get("shutdown_root_read_only") is not True
        or report.get("managed_mounts_remaining") != 0
        or report.get("qemu_status") != 0
    ):
        raise RuntimeError("active Mount unit did not survive PID 1 re-execution")
    report.update(
        pid1_identity_preserved=True,
        mount_restored=True,
        mount_identity_preserved=True,
        tmpfs_data_preserved=True,
        mount_stopped_cleanly=True,
    )
    serial.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))


def test_reexec_active_automount(options):
    image = options.image or IMAGE
    target = "reexec-active-automount.target"
    args = guest_kernel(
        qemu(image, options.memory, options.cpus, snapshot=True),
        "init=/usr/bin/rynit",
        f"rynit.target={target}",
        image=image,
    )
    serial = STATE / f"{image.stem}-reexec-active-automount-test.serial"
    try:
        report = supervise(
            args,
            serial,
            max(options.timeout, 60),
            success=lambda line: line.startswith("RYNIT_REEXEC_AUTOMOUNT_ACTIVE_SUCCESS "),
            echo=options.verbose,
        )
    except RuntimeError as error:
        captured = serial.read_text(errors="replace")
        failure = next(
            (
                line.strip()
                for line in captured.splitlines()
                if line.startswith("RYNIT_REEXEC_AUTOMOUNT_ACTIVE_FAILED ")
            ),
            None,
        )
        if failure is not None:
            raise RuntimeError(f"guest reported {failure}; {error}") from error
        raise
    captured = serial.read_text(errors="replace")
    state = parse_reexec_active_automount_state(captured)
    if (
        state != (1, 1, 1, 1, 1, 1)
        or "RYNIT_REEXEC_AUTOMOUNT_ACTIVE_FAILED" in captured
        or report.get("target") != target
        or report.get("shutdown_forced") is not False
        or report.get("shutdown_root_read_only") is not True
        or report.get("managed_mounts_remaining") != 0
        or report.get("qemu_status") != 0
    ):
        raise RuntimeError(
            "active automount and backing Mount did not survive PID 1 re-execution"
        )
    report.update(
        pid1_identity_preserved=True,
        automount_identity_preserved=True,
        backing_mount_identity_preserved=True,
        mounted_data_preserved=True,
        expiry_deadline_restored=True,
        automount_reactivated_after_expiry=True,
    )
    serial.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))


def test_reexec_automount_refusal(options):
    image = options.image or IMAGE
    target = "reexec-automount-refusal.target"
    args = guest_kernel(
        qemu(image, options.memory, options.cpus, snapshot=True),
        "init=/usr/bin/rynit",
        f"rynit.target={target} rynit.vm-reexec-worker-gate=1",
        image=image,
    )
    serial = STATE / f"{image.stem}-reexec-automount-refusal-test.serial"
    try:
        report = supervise(
            args,
            serial,
            max(options.timeout, 120),
            success=lambda line: line.startswith("RYNIT_REEXEC_AUTOMOUNT_REFUSAL_SUCCESS "),
            echo=options.verbose,
        )
    except RuntimeError as error:
        captured = serial.read_text(errors="replace")
        failure = next(
            (
                line.strip()
                for line in captured.splitlines()
                if line.startswith("RYNIT_REEXEC_AUTOMOUNT_REFUSAL_FAILED ")
            ),
            None,
        )
        if failure is not None:
            raise RuntimeError(f"guest reported {failure}; {error}") from error
        raise
    captured = serial.read_text(errors="replace")
    if (
        not parse_reexec_automount_refusal_state(captured)
        or captured.count("RYNIT_REEXEC_AUTOMOUNT_REFUSAL_SUCCESS ") != 1
        or "RYNIT_REEXEC_AUTOMOUNT_REFUSAL_FAILED" in captured
        or report.get("target") != target
        or report.get("shutdown_forced") is not False
        or report.get("shutdown_root_read_only") is not True
        or report.get("managed_mounts_remaining") != 0
        or report.get("qemu_status") != 0
    ):
        raise RuntimeError(
            "autofs request and active mount-worker refusal did not preserve manager state"
        )
    report.update(
        attach_request_refusal_verified=True,
        expiry_request_refusal_verified=True,
        manager_responsive_after_refusals=True,
        settled_automount_reexec_verified=True,
        expiry_and_reactivation_completed=True,
    )
    serial.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))


def test_rollback(options):
    """Prove a failed default Rynit boot still permits Dinit recovery."""
    image = options.image or IMAGE
    with guest_test_artifacts("rollback-test-") as directory:
        overlay = Path(directory) / "rollback.qcow2"
        run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", str(image.resolve()), str(overlay)])

        setup_command = (
            "set -Ee; test \"$(cat /sys/class/dmi/id/product_name)\" = RynitLab; "
            "test \"$(blkid -s LABEL -o value /dev/vda1)\" = RYNIT_ARTIX; "
            "grep -Fx 'set default=rynit' /boot/grub/grub.cfg; "
            "grep -F \"menuentry 'Artix Linux (Dinit recovery)' --id dinit\" /boot/grub/grub.cfg; "
            "test -x /usr/bin/rynit; mv /usr/bin/rynit /usr/bin/rynit.rollback-test-disabled; "
            "sync; echo RYNIT_ROLLBACK_FAULT_INJECTED; exec /usr/lib/initcpio/busybox poweroff -f"
        )
        setup_args = guest_kernel(
            qemu(overlay, options.memory, options.cpus),
            "init=/usr/bin/bash",
            image=image,
        )
        setup_report = supervise(
            setup_args,
            STATE / f"{image.stem}-rollback-setup.serial",
            options.timeout,
            inject=setup_command,
            success="RYNIT_ROLLBACK_FAULT_INJECTED",
            echo=options.verbose,
        )
        if setup_report.get("qemu_status") != 0:
            raise RuntimeError("rollback fault injection did not shut down cleanly")

        failed_boot_serial = STATE / f"{image.stem}-rollback-failed-rynit.serial"
        failed_boot_report = supervise(
            qemu(overlay, options.memory, options.cpus),
            failed_boot_serial,
            options.timeout,
            stop_at=lambda times: "initramfs_emergency_shell_ms" in times,
            echo=options.verbose,
        )
        failed_boot = failed_boot_serial.read_text(errors="replace")
        failed_boot_console = ANSI.sub(b"", failed_boot_serial.read_bytes()).decode(errors="replace")
        if (
            "Booting `Artix Linux (Rynit)'" not in failed_boot_console
            or
            "ERROR: Root device mounted successfully, but /usr/bin/rynit does not exist." not in failed_boot
            or "Bailing out, you are on your own." not in failed_boot
            or failed_boot_report.get("missing_rynit_init_ms") is None
            or failed_boot_report.get("initramfs_emergency_shell_ms") is None
        ):
            raise RuntimeError("the default Rynit boot did not enter the expected initramfs recovery shell")

        recovery_serial = STATE / f"{image.stem}-rollback-dinit-recovery.serial"
        recovery_report = supervise(
            qemu(overlay, options.memory, options.cpus),
            recovery_serial,
            options.timeout,
            select_dinit=True,
            success="DINIT_RECOVERY_READY",
            stop_at=lambda times: "success_ms" in times and "console_login_ms" in times,
            echo=options.verbose,
        )
        recovery = recovery_serial.read_text(errors="replace")
        recovery_console = ANSI.sub(b"", recovery_serial.read_bytes()).decode(errors="replace")
        if (
            "*Artix Linux (Dinit recovery)" not in recovery_console
            or
            "DINIT_RECOVERY_READY" not in recovery
            or not LOGIN_PROMPT.search(recovery)
            or "host_target_signal_ms" in recovery_report
        ):
            raise RuntimeError("Dinit did not reach its recovery marker and console login")

        overlay_check = run(
            ["qemu-img", "check", str(overlay)],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        ).stdout
        report = {
            "fault_injection": setup_report,
            "failed_rynit_default_boot": failed_boot_report,
            "dinit_recovery": recovery_report,
            "failed_boot_entry": "Artix Linux (Rynit)",
            "recovery_boot_entry": "Artix Linux (Dinit recovery)",
            "dinit_boot_was_selected_from_grub": True,
            "rynit_binary_missing_only_in_disposable_overlay": True,
            "disposable_overlay_check": overlay_check.strip(),
        }
        report_path = STATE / f"{image.stem}-rollback.json"
        report_path.write_text(json.dumps(report, indent=2) + "\n")
        print(json.dumps(report, indent=2))


def parse_reexec_identity(serial):
    match = REEXEC_SUCCESS.search(serial)
    if match is None:
        return None
    (
        pid1_before,
        pid1_after,
        service_before,
        service_after,
        start_before,
        start_after,
        log_after_count,
    ) = map(int, match.groups())
    if (
        pid1_before != pid1_after
        or service_before <= 1
        or service_before != service_after
        or start_before != start_after
        or log_after_count != 1
    ):
        return None
    return service_before, start_before


def parse_reexec_full_run_state(serial):
    pressure = REEXEC_FULL_RUN_PRESSURE.search(serial)
    restored = REEXEC_FULL_RUN_RECOVERED.search(serial)
    if pressure is None or restored is None:
        return None
    filled_before, limit_before = map(int, pressure.groups())
    filled_after, limit_after, original_size, restored_size = map(int, restored.groups())
    if (
        filled_before <= 0
        or limit_before <= 0
        or filled_before != filled_after
        or limit_before != limit_after
        or original_size <= 0
        or restored_size != original_size
    ):
        return None
    return filled_before, limit_before, original_size, restored_size


def parse_reexec_failure_recovered(serial):
    match = REEXEC_FAILURE_RECOVERED.search(serial)
    if match is None:
        return None
    (
        pid1_before,
        pid1_after,
        service_before,
        service_after,
        start_before,
        start_after,
        log_after_count,
    ) = map(int, match.groups())
    if (
        pid1_before != pid1_after
        or service_before <= 1
        or service_before != service_after
        or start_before != start_after
        or log_after_count != 1
    ):
        return None
    return service_before, start_before


def parse_reexec_rollback_recovered(serial):
    match = REEXEC_ROLLBACK_RECOVERED.search(serial)
    if match is None:
        return None
    (
        pid1_before,
        pid1_after,
        service_before,
        service_after,
        start_before,
        start_after,
        log_after_count,
    ) = map(int, match.groups())
    if (
        pid1_before != pid1_after
        or service_before <= 1
        or service_before != service_after
        or start_before != start_after
        or log_after_count != 1
    ):
        return None
    return service_before, start_before


def parse_reexec_rollback_state(serial):
    return True if len(REEXEC_ROLLBACK_STATE.findall(serial)) == 1 else None


def parse_reexec_handoff_fault_rejected(serial, expected_fault):
    matches = REEXEC_HANDOFF_FAULT_REJECTED.findall(serial)
    return True if matches == [expected_fault] else None


def parse_reexec_zram_state(serial):
    """Require one identity-preserving active-ZRAM handoff and post-handoff I/O."""
    if (len(REEXEC_ZRAM_SUCCESS.findall(serial)) != 1
            or len(REEXEC_ZRAM_PAGEOUT_SUCCESS.findall(serial)) != 1
            or len(REEXEC_ZRAM_PAGEOUT.findall(serial)) != 1):
        return None
    return True


def parse_reexec_swapfile_state(serial):
    """Require one identity-preserving active-swapfile handoff and pageout."""
    if (len(REEXEC_SWAPFILE_SUCCESS.findall(serial)) != 1
            or len(REEXEC_SWAPFILE_PAGEOUT_SUCCESS.findall(serial)) != 1
            or len(REEXEC_SWAPFILE_PAGEOUT.findall(serial)) != 1):
        return None
    return True


def parse_reexec_child_exit_recovered(serial):
    return True if REEXEC_CHILD_EXIT_RECOVERED.search(serial) else None


def parse_reexec_multi_identity(serial):
    match = REEXEC_MULTI_SUCCESS.search(serial)
    if match is None:
        return None
    pid_before, pid_after, start_before, start_after, log_after_count = map(
        int, match.groups()
    )
    if (
        pid_before <= 1
        or pid_before != pid_after
        or start_before != start_after
        or log_after_count != 1
    ):
        return None
    return pid_before, start_before


def parse_reexec_notify_identity(serial):
    match = REEXEC_NOTIFY_SUCCESS.search(serial)
    if match is None:
        return None
    (
        pid_before,
        pid_after,
        start_before,
        start_after,
        service_log_count,
        event_count,
        watchdog_expired,
    ) = map(int, match.groups())
    if (
        pid_before <= 1
        or pid_before != pid_after
        or start_before != start_after
        or service_log_count != 1
        or event_count != 1
        or watchdog_expired != 1
    ):
        return None
    return pid_before, start_before


def parse_reexec_forking_identity(serial):
    match = REEXEC_FORKING_SUCCESS.search(serial)
    if match is None:
        return None
    pid_before, pid_after, start_before, start_after = map(int, match.groups())
    if (
        pid_before <= 1
        or pid_before != pid_after
        or start_before != start_after
    ):
        return None
    return pid_before, start_before


def parse_reexec_timer_state(serial):
    match = REEXEC_TIMER_SUCCESS.search(serial)
    if match is None:
        return None
    before_ms, after_ms, elapsed_ms, timer_fired = map(int, match.groups())
    if (
        before_ms <= 1_000
        or after_ms == 0
        or abs(after_ms - max(0, before_ms - elapsed_ms)) > 100
        or timer_fired != 1
    ):
        return None
    return before_ms, after_ms, elapsed_ms


def parse_reexec_calendar_state(serial):
    match = REEXEC_CALENDAR_SUCCESS.search(serial)
    if match is None:
        return None
    before_ms, after_ms, elapsed_ms, stamp_before, stamp_after, fired = map(int, match.groups())
    if (
        before_ms <= 350
        or after_ms == 0
        or abs(after_ms - max(0, before_ms - elapsed_ms)) > 150
        or stamp_before <= 0
        or stamp_after <= stamp_before
        or fired != 1
    ):
        return None
    return before_ms, after_ms, elapsed_ms, stamp_before, stamp_after, fired


def parse_reexec_path_state(serial):
    match = REEXEC_PATH_SUCCESS.search(serial)
    if match is None:
        return None
    state = tuple(map(int, match.groups()))
    return state if state == (1, 1, 1, 1, 1) else None


def parse_reexec_socket_state(serial):
    match = REEXEC_SOCKET_SUCCESS.search(serial)
    if match is None:
        return None
    state = tuple(map(int, match.groups()))
    return state if state == (1, 1, 1, 1) else None


def parse_reexec_automount_state(serial):
    match = REEXEC_AUTOMOUNT_SUCCESS.search(serial)
    if match is None:
        return None
    state = tuple(map(int, match.groups()))
    return state if state == (1, 1, 1) else None


def parse_reexec_mount_state(serial):
    match = REEXEC_MOUNT_SUCCESS.search(serial)
    if match is None:
        return None
    state = tuple(map(int, match.groups()))
    return state if state == (1, 1, 1, 1, 1) else None


def parse_reexec_active_automount_state(serial):
    match = REEXEC_ACTIVE_AUTOMOUNT_SUCCESS.search(serial)
    if match is None:
        return None
    state = tuple(map(int, match.groups()))
    return state if state == (1, 1, 1, 1, 1, 1) else None


def parse_reexec_automount_refusal_state(serial):
    return REEXEC_AUTOMOUNT_REFUSAL_SUCCESS.search(serial) is not None


def test(options):
    supervisor = getattr(options, "supervisor", "rynit")
    if supervisor != "rynit" and options.kind != "desktop":
        raise RuntimeError("alternate supervisor options are supported only for desktop readiness tests")
    if options.launch_mode and options.kind in ("clone3", "reexec", "reexec-full-run", "reexec-child-exit", "reexec-handoff-manifest", "reexec-handoff-version", "reexec-failure", "reexec-rollback", "reexec-rollback-late", "reexec-config-race", "reexec-multi", "reexec-notify", "reexec-calendar", "reexec-path", "reexec-socket", "reexec-automount", "reexec-mount", "reexec-automount-active", "reexec-automount-refusal", "panic-recovery", "rollback", "grub", "dinit", "dinit-marker-failure", "logging", "shutdown-timeout", "interactive", "desktop", "desktop-audio", "desktop-gaming", "desktop-reexec", "display-manager", "display-manager-greeter", "display-manager-reexec"):
        raise RuntimeError("this suite does not accept a launch mode override")
    if options.kind == "panic-recovery":
        return test_panic_recovery(options)
    if options.kind == "clone3":
        return test_clone3(options, options.image or IMAGE)
    if options.kind == "rollback":
        return test_rollback(options)
    if options.kind == "reexec":
        return test_reexec(options)
    if options.kind == "reexec-full-run":
        return test_reexec(options)
    if options.kind == "reexec-child-exit":
        return test_reexec(options, child_exit=True)
    if options.kind == "reexec-handoff-manifest":
        return test_reexec(options, handoff_fault="manifest")
    if options.kind == "reexec-handoff-version":
        return test_reexec(options, handoff_fault="version")
    if options.kind == "reexec-failure":
        return test_reexec(options, fail_exec=True)
    if options.kind == "reexec-rollback":
        return test_reexec(options, fail_restore=True)
    if options.kind == "reexec-config-race":
        return test_reexec(options, fail_restore=True)
    if options.kind == "reexec-rollback-late":
        return test_reexec(options, fail_restore=True, multi_service=True, notify_service=True)
    if options.kind == "reexec-multi":
        return test_reexec(options, multi_service=True)
    if options.kind == "reexec-notify":
        return test_reexec(options, multi_service=True, notify_service=True)
    if options.kind == "reexec-calendar":
        return test_reexec_calendar(options)
    if options.kind == "reexec-path":
        return test_reexec_path(options)
    if options.kind == "reexec-socket":
        return test_reexec_socket(options)
    if options.kind == "reexec-automount":
        return test_reexec_automount(options)
    if options.kind == "reexec-mount":
        return test_reexec_mount(options)
    if options.kind == "reexec-automount-active":
        return test_reexec_active_automount(options)
    if options.kind == "reexec-automount-refusal":
        return test_reexec_automount_refusal(options)
    if options.kind == "shutdown-timeout":
        image = options.image or IMAGE
        args = guest_kernel(
            qemu(image, options.memory, options.cpus, snapshot=True),
            "init=/usr/bin/rynit",
            "rynit.target=shutdown-timeout.target",
            image=image,
        )
        serial = STATE / f"{image.stem}-shutdown-timeout-test.serial"
        report = supervise(
            args,
            serial,
            max(options.timeout, 65),
            success="RYNIT_SHUTDOWN_TIMEOUT_FORCED_KILL",
            echo=options.verbose,
        )
        captured = serial.read_text(errors="replace")
        if (
            report.get("shutdown_forced") is not True
            or report.get("shutdown_root_read_only") is not True
            or report.get("managed_mounts_remaining") != 0
            or "kernel_poweroff_ms" not in report
            or report.get("qemu_status") != 0
            or "RYNIT_SHUTDOWN_TIMEOUT_FORCED_KILL" not in captured
        ):
            raise RuntimeError("system PID 1 did not force-kill the held service and power off cleanly")
        print(json.dumps(report, indent=2))
        return
    if options.kind in ("display-manager", "display-manager-greeter", "display-manager-reexec"):
        image = options.image or IMAGE
        greeter_only = options.kind == "display-manager-greeter"
        serial = STATE / f"{image.stem}-{options.kind}-test.serial"
        run_display_manager(image, options.memory, options.cpus, options.timeout, serial,
                            echo=options.verbose, greeter_only=greeter_only,
                            desktop_reexec=options.kind == "display-manager-reexec")
        return
    if options.kind in ("interactive", "desktop", "desktop-audio", "desktop-gaming", "desktop-reexec"):
        image = options.image or IMAGE
        supervisor_suffix = "" if supervisor == "rynit" else f"-{supervisor}"
        log = STATE / f"{image.stem}-{options.kind}{supervisor_suffix}-test.serial"
        report = run_interactive(image, options.memory, options.cpus, options.timeout, log,
                                 desktop=options.kind != "interactive",
                                 audio=options.kind == "desktop-audio", gaming=options.kind == "desktop-gaming",
                                 desktop_reexec=options.kind == "desktop-reexec",
                                 echo=options.verbose, supervisor=supervisor)
        print(json.dumps(report, indent=2))
        return
    if options.kind == "logging":
        return test_logging(options, options.image or IMAGE)
    if options.kind == "fish-completions":
        return test_provisioned_service(options, options.image or IMAGE,
                                        name="fish-completions",
                                        target="fish-completions-lab.target")
    if options.kind == "syslog":
        return test_provisioned_service(options, options.image or IMAGE, name="syslog", target="logging.target")
    if options.kind == "network":
        return test_provisioned_service(options, options.image or IMAGE, name="network", target="network-lab.target")
    if options.kind == "wifi":
        return test_provisioned_service(options, options.image or IMAGE, name="wifi", target="wifi-lab.target")
    if options.kind == "seatd":
        return test_provisioned_service(options, options.image or IMAGE, name="seatd", target="seatd-lab.target",
                                        fixtures=("guest-seatd-client.c",))
    if options.kind == "polkit":
        return test_provisioned_service(options, options.image or IMAGE, name="polkit", target="polkit-lab.target")
    if options.kind == "seccomp":
        return test_provisioned_service(options, options.image or IMAGE, name="seccomp", target="seccomp-lab.target")
    if options.kind == "endurance":
        return test_provisioned_service(options, options.image or IMAGE, name="endurance", target="endurance-lab.target")
    if options.kind == "memprofile":
        return test_provisioned_service(options, options.image or IMAGE, name="memprofile", target="memprofile-lab.target")
    if options.kind == "namespace":
        return test_provisioned_service(options, options.image or IMAGE, name="namespace", target="namespace-lab.target")
    if options.kind == "luks":
        return test_provisioned_service(
            options,
            options.image or IMAGE,
            name="luks",
            target="luks-lab.target",
            fixtures=("guest-luks-linear-layer.sh",),
        )
    if options.kind == "sdlisten":
        return test_provisioned_service(options, options.image or IMAGE, name="sdlisten", target="sdlisten-lab.target")
    if options.kind == "sdnotify":
        return test_provisioned_service(options, options.image or IMAGE, name="sdnotify", target="sdnotify-lab.target")
    if options.kind == "launch":
        return test_provisioned_service(options, options.image or IMAGE, name="launch", target="launch-lab.target")
    if options.kind == "graph":
        return test_provisioned_service(options, options.image or IMAGE, name="graph", target="graph-lab.target")
    if options.kind == "caps":
        return test_provisioned_service(options, options.image or IMAGE, name="caps", target="caps-lab.target")
    if options.kind == "restart-delay":
        return test_provisioned_service(
            options, options.image or IMAGE, name="restart-delay", target="restart-delay-lab.target",
            fixtures=("services/restart-delay.service", "services/restart-delay-lab.target",
                      "services/restart-delay-driver.service", "services/restart-delay-driver.timer"),
        )
    if options.kind == "dinit-migrate":
        return test_provisioned_service(
            options, options.image or IMAGE, name="dinit-migrate", target="dinit-migrate-lab.target",
            fixtures=("fixtures/dinit-migrate-default", "fixtures/dinit-migrate-explicit",
                      "fixtures/dinit-migrate-background", "fixtures/dinit-migrate-environment"),
        )
    if options.kind == "systemd-migrate":
        return test_provisioned_service(
            options, options.image or IMAGE, name="systemd-migrate", target="systemd-migrate-lab.target",
            fixtures=("fixtures/systemd-migrate-echo.service", "fixtures/systemd-migrate-echo.socket"),
        )
    if options.kind == "gaming":
        return test_provisioned_service(options, options.image or IMAGE, name="gaming", target="gaming-lab.target")
    if options.kind == "gamemode":
        return test_provisioned_service(options, options.image or IMAGE,
                                        name="gamemode", target="gamemode-lab.target",
                                        fixtures=("guest-gamemode-session.sh",
                                                  "guest-gamemode-held-probe.sh"))
    if options.kind == "type-semantics":
        return test_provisioned_service(options, options.image or IMAGE,
                                        name="type-semantics", target="type-semantics-lab.target")
    if options.kind == "condition-path":
        return test_provisioned_service(options, options.image or IMAGE,
                                        name="condition-path", target="condition-path-lab.target")
    if options.kind == "environment-file":
        return test_provisioned_service(options, options.image or IMAGE,
                                        name="environment-file", target="environment-file-lab.target",
                                        fixtures=("guest-environment-file-probe.sh",))
    if options.kind == "reload":
        return test_provisioned_service(options, options.image or IMAGE, name="reload", target="reload-lab.target")
    if options.kind == "isolation":
        return test_provisioned_service(options, options.image or IMAGE, name="isolation", target="isolation-lab.target")
    if options.kind == "delegation":
        return test_provisioned_service(
            options,
            options.image or IMAGE,
            name="delegation",
            target="delegation-lab.target",
            fixtures=("guest-delegation-worker.sh",),
        )
    if options.kind == "zram":
        return test_provisioned_service(options, options.image or IMAGE, name="zram", target="zram-lab.target",
                                        fixtures=("guest-zram-pageout.c",))
    if options.kind == "swapfile":
        return test_provisioned_service(options, options.image or IMAGE, name="swapfile",
                                        target="swapfile-lab.target",
                                        fixtures=("guest-zram-pageout.c",))
    if options.kind == "dinit-marker-failure":
        return test_dinit_marker_failure(options, options.image or IMAGE)
    if options.kind in ("activation", "socket", "automount", "forking", "session", "restart-policies"):
        return test_activation(options, options.image or IMAGE)
    if options.kind in ("mount", "fstab", "artix"):
        with tempfile.TemporaryDirectory(prefix="mount-test-", dir=STATE) as temp:
            disk = Path(temp) / "scratch.raw"
            with disk.open("xb") as stream:
                stream.truncate(64 * 1024 * 1024)
            if options.kind == "fstab":
                swap = Path(temp) / "swap.raw"
                with swap.open("xb") as stream:
                    stream.truncate(32 * 1024 * 1024)
                pass_one = Path(temp) / "pass-one.raw"
                with pass_one.open("xb") as stream:
                    stream.truncate(32 * 1024 * 1024)
                return test_activation(options, options.image or IMAGE, disk, swap, pass_one)
            return test_activation(options, options.image or IMAGE, disk)
    if options.kind == "dinit":
        image = options.image or SOURCE_BASE
        args = qemu(image, options.memory, options.cpus, snapshot=True)
        report = supervise(args, STATE / f"{image.stem}-dinit-test.serial", options.timeout, select_dinit=True, success="DINIT_RECOVERY_READY",
                           stop_at=lambda times: "success_ms" in times and "console_login_ms" in times, echo=options.verbose)
    elif options.kind == "grub":
        image = options.image or IMAGE
        args = qemu(image, options.memory, options.cpus, snapshot=True)
        report = supervise(args, STATE / f"{image.stem}-grub-test.serial", options.timeout,
                           stop_at=lambda times: "host_target_signal_ms" in times and "console_login_ms" in times, echo=options.verbose)
        if "host_target_signal_ms" not in report or "console_login_ms" not in report:
            raise RuntimeError("GRUB boot did not reach the Rynit target and serial login")
    else:
        image = options.image or IMAGE
        launch = f" rynit.launch={options.launch_mode}" if options.launch_mode else ""
        training = " rynit.learn=1" if options.learn else ""
        args = guest_kernel(qemu(image, options.memory, options.cpus, snapshot=True), "init=/usr/bin/rynit", f"rynit.target=smoke.target{launch}{training}", image=image)
        learn_suffix = "-learn" if options.learn else ""
        serial = STATE / f"{image.stem}-smoke{learn_suffix}-test.serial"
        report = supervise(args, serial, options.timeout,
                           success="RYNIT_SMOKE_COMPLETE", echo=options.verbose)
        if (report.get("target") != "smoke.target"
                or "kernel_poweroff_ms" not in report
                or report.get("shutdown_forced") is not False
                or report.get("shutdown_root_read_only") is not True
                or report.get("managed_mounts_remaining") != 0):
            raise RuntimeError("smoke boot did not reach the requested target and power off cleanly")
        captured = serial.read_text(errors="replace")
        if "RYNIT_DAEMON_REEXEC_LIVE_STATE_PRESERVED" not in captured:
            raise RuntimeError("smoke boot did not verify live daemon-reexec state preservation")
        for marker in ("RYNIT_ANALYZER_LATENCY_COMPLETE", "RYNIT_ANALYZER_OPTIMIZE_COMPLETE"):
            if marker not in captured:
                raise RuntimeError(f"smoke boot did not complete {marker}")
        if "RYNIT_SHUTDOWN_SECOND_SIGNAL_HANDLED" not in captured:
            raise RuntimeError("shutdown test did not handle the second signal while remaining in the stopping state")
        for start, end, name in [("RYNIT_TIMELINE_BEGIN", "RYNIT_TIMELINE_END", "boot.svg"),
                                 ("RYNIT_REPORT_BEGIN", "RYNIT_REPORT_END", "boot.json")]:
            if start in captured and end in captured:
                value = captured.split(start, 1)[1].split(end, 1)[0].strip()
                if name.endswith(".json"): value = extract_json_document(value)
                (STATE / f"{image.stem}-{name}").write_text(value + "\n")
    print(json.dumps(report, indent=2))


def run_interactive(image, memory, cpus, timeout, serial, *, desktop=False, audio=False, gaming=False,
                    desktop_reexec=False, echo=False, desktop_schedule="static", desktop_learn=False,
                    persistent=False, supervisor="rynit", boot_image=None):
    if supervisor not in ("rynit", "dinit", "openrc", "s6", "runit", "systemd"):
        raise ValueError("interactive desktop boot supports Rynit, Dinit, OpenRC, s6, runit, or systemd as the system supervisor")
    if desktop_schedule not in ("static", "adaptive"):
        raise ValueError("desktop scheduler policy must be static or adaptive")
    if desktop_reexec and not desktop:
        raise ValueError("desktop re-execution testing requires the desktop session")
    if supervisor in ("dinit", "openrc", "s6", "runit", "systemd") and (not desktop or audio or gaming or desktop_reexec or persistent):
        raise ValueError(f"{supervisor} comparison currently supports the disposable desktop readiness scenario only")
    password = secrets.token_hex(16)

    def stage(directory):
        source = directory / "login-password"
        source.write_text(password + "\n")
        source.chmod(0o600)
        if audio:
            from audio_probe import create_stimulus
            create_stimulus(directory / "audio-probe.wav")

    with tempfile.TemporaryDirectory(prefix="interactive-test-", dir=STATE) as temp:
        seed = mkseed(Path(temp), stage)
        args = qemu(image, memory, cpus, seed=seed, snapshot=not persistent)
        if audio:
            audio_capture = Path(temp) / "capture.wav"
            args += ["-audiodev", f"wav,id=audio,path={audio_capture}",
                     "-device", "intel-hda", "-device", "hda-output,audiodev=audio"]
        target = "reexec-desktop-lab.target" if desktop_reexec else "interactive-lab.target"
        extra = f"rynit.target={target}" if supervisor == "rynit" else ""
        if supervisor == "dinit":
            extra = "rynit.desktop-supervisor=dinit"
        elif supervisor == "openrc":
            extra = "rynit.desktop-supervisor=openrc"
        elif supervisor == "s6":
            extra = "rynit.desktop-supervisor=s6"
        elif supervisor == "runit":
            # Artix's native runit stage-2 selects this directory name from
            # the kernel command line when it calls runsvchdir.
            extra = "rynit.desktop-supervisor=runit rynit-desktop"
        elif supervisor == "systemd":
            extra = "rynit.desktop-supervisor=systemd systemd.unit=multi-user.target"
        if desktop:
            extra += f" rynit.desktop-schedule={desktop_schedule}"
            if desktop_learn:
                extra += " rynit.desktop-learn=1"
            if gaming:
                extra += " rynit.desktop-gaming=1"
            if desktop_reexec:
                extra += " rynit.vm-reexec-test=1 rynit.desktop-reexec=1"
        init = {
            "rynit": "init=/usr/bin/rynit",
            "dinit": "init=/usr/lib/rynit/guest-dinit-desktop-init",
            "openrc": "init=/usr/lib/rynit/guest-openrc-desktop-init",
            "s6": "init=/usr/lib/rynit/guest-s6-desktop-init",
            "runit": "init=/usr/lib/rynit/guest-runit-desktop-init",
            "systemd": "init=/usr/lib/systemd/systemd",
        }[supervisor]
        args = guest_kernel(
            args, init, extra, image=boot_image or image,
            root_label="RYNIT_ARCH" if supervisor == "systemd" else "RYNIT_ARTIX",
        )
        stop_at = None if persistent else lambda times: "interactive_logout_ms" in times
        ready = (
            (lambda line: "DINIT_RECOVERY_READY" in line)
            if supervisor == "dinit"
            else (lambda line: "RYNIT_OPENRC_DESKTOP_SYSTEM_READY" in line)
            if supervisor == "openrc"
            else (lambda line: "RYNIT_S6_DESKTOP_SYSTEM_READY" in line)
            if supervisor == "s6"
            else (lambda line: "RYNIT_RUNIT_DESKTOP_SYSTEM_READY" in line)
            if supervisor == "runit"
            else (lambda line: "RYNIT_SYSTEMD_DESKTOP_SYSTEM_READY" in line)
            if supervisor == "systemd"
            else None
        )
        report = supervise(
            args,
            serial,
            timeout,
            success=ready,
            serial_login=SerialLogin(password, desktop=desktop, supervisor=supervisor),
            stop_at=stop_at,
            echo=echo,
        )
        captured = serial.read_bytes()
        expected_target = (
            "DINIT_RECOVERY_READY"
            if supervisor == "dinit"
            else "RYNIT_OPENRC_DESKTOP_SYSTEM_READY"
            if supervisor == "openrc"
            else "RYNIT_S6_DESKTOP_SYSTEM_READY"
            if supervisor == "s6"
            else "RYNIT_RUNIT_DESKTOP_SYSTEM_READY"
            if supervisor == "runit"
            else "RYNIT_SYSTEMD_DESKTOP_SYSTEM_READY"
            if supervisor == "systemd"
            else "reexec-desktop-lab.target" if desktop_reexec else "interactive-lab.target"
        )
        if supervisor == "dinit":
            report["target"] = "DINIT_RECOVERY_READY" if "dinit_ready_ms" in report else None
            report["system_supervisor"] = "dinit"
            report["system_ready_marker_ms"] = report.get("dinit_ready_ms")
        elif supervisor == "openrc":
            report["target"] = "RYNIT_OPENRC_DESKTOP_SYSTEM_READY" if "openrc_ready_ms" in report else None
            report["system_supervisor"] = "openrc"
            report["system_ready_marker_ms"] = report.get("openrc_ready_ms")
        elif supervisor == "s6":
            report["target"] = "RYNIT_S6_DESKTOP_SYSTEM_READY" if "s6_ready_ms" in report else None
            report["system_supervisor"] = "s6"
            report["system_ready_marker_ms"] = report.get("s6_ready_ms")
        elif supervisor == "runit":
            report["target"] = "RYNIT_RUNIT_DESKTOP_SYSTEM_READY" if "runit_ready_ms" in report else None
            report["system_supervisor"] = "runit"
            report["system_ready_marker_ms"] = report.get("runit_ready_ms")
        elif supervisor == "systemd":
            report["target"] = "RYNIT_SYSTEMD_DESKTOP_SYSTEM_READY" if "systemd_ready_ms" in report else None
            report["system_supervisor"] = "systemd"
            report["system_ready_marker_ms"] = report.get("systemd_ready_ms")
        else:
            report["system_supervisor"] = "rynit"
            report["system_ready_marker_ms"] = report.get("host_target_signal_ms")
        if report.get("target") != expected_target or "interactive_logout_ms" not in report:
            report["error"] = "interactive login did not complete"
        elif password.encode() in captured:
            report["error"] = "the guest unexpectedly echoed the disposable login password"
        elif desktop:
            try:
                desktop_resources(captured, report, expected_schedule=desktop_schedule,
                                  require_profile=desktop_schedule == "adaptive" and not desktop_learn,
                                  trained=desktop_learn)
                if desktop_reexec:
                    if DESKTOP_REEXEC_SUCCESS.search(captured) is None:
                        raise ValueError("system PID 1 re-exec or live desktop identity check failed")
                    report["desktop_system_reexec_verified"] = True
            except (ValueError, KeyError, StopIteration, TypeError) as error:
                report["error"] = f"failed to read desktop evidence: {error}"
            if persistent and "kernel_poweroff_ms" not in report:
                report["error"] = "persistent desktop boot did not reach timer-driven clean poweroff"
        if audio and not report.get("error"):
            from audio_probe import save_qemu_capture, verify_capture
            try:
                if b"RYNIT_DESKTOP_AUDIO_PLAYED" not in captured.splitlines():
                    raise ValueError("missing guest playback completion")
                wav = serial.with_suffix(".wav")
                repaired = save_qemu_capture(audio_capture, wav)
                report["desktop_audio"] = verify_capture(wav)
                report["desktop_audio"]["wav_sizes_finalized_by_harness"] = repaired
            except (OSError, ValueError, EOFError, wave.Error) as error:
                report["error"] = f"failed to verify HDA audio: {error}"
        serial.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
        if report.get("error"):
            raise RuntimeError(f"{report['error']}. See {serial}")
        return report


def display_manager_readiness(text, *, greeter_only=False):
    if greeter_only:
        pattern = (
            r"RYNIT_DISPLAY_MANAGER_GREETER_READY sddm_pid=(\d+) "
            r"greeter_pid=(\d+) xorg_pid=(\d+)"
        )
    else:
        pattern = (
            r"RYNIT_DISPLAY_MANAGER_READY sddm_pid=(\d+) greeter_pid=(\d+|autologin) "
            r"xorg_pid=(\d+) user_manager_pid=(\d+) session=(\S+) pss_kib=(\d+)"
        )
    return re.search(rf"(?<!\S){pattern}(?=\s|$)", text, re.MULTILINE)


def display_manager_reexec_readiness(text):
    pattern = (
        r"(?<!\S)RYNIT_DISPLAY_MANAGER_REEXEC_SUCCESS pid1_same=1 sddm_same=1 "
        r"xorg_same=1 user_manager_same=1 session_bus_same=1 labwc_same=1 "
        r"pipewire_same=1 wireplumber_same=1 system_services_same=1 "
        r"system_service_processes=([3-9]|[1-9][0-9]+)(?=\s|$)"
    )
    return re.search(pattern, text)


def run_display_manager(
    image, memory, cpus, timeout, serial, *, echo=False, greeter_only=False,
    desktop_reexec=False,
):
    if greeter_only and desktop_reexec:
        raise ValueError("the SDDM re-execution scenario uses the autologin desktop")
    args = qemu(image, memory, cpus, snapshot=True)
    # SDDM asks logind whether seat0 is graphically capable. Provide QEMU's
    # emulated Bochs display device while keeping QEMU headless; no physical
    # GPU or passthrough is involved, and this is only a display-manager boot test.
    args += ["-device", "bochs-display"]
    target = (
        "display-manager-reexec-lab.target"
        if desktop_reexec
        else "display-manager-lab.target"
    )
    kernel_args = [
        "init=/usr/bin/rynit",
        f"rynit.target={target}",
        "rynit.display-manager-probe-sddm-prestart=1",
    ]
    if greeter_only:
        kernel_args.append("rynit.display-manager-mode=greeter")
    if desktop_reexec:
        kernel_args.extend((
            "rynit.display-manager-mode=reexec",
            "rynit.vm-reexec-test=1",
            "rynit.desktop-reexec=1",
        ))
    args = guest_kernel(args, kernel_args[0], " ".join(kernel_args[1:]), image=image)
    marker = (
        "RYNIT_DISPLAY_MANAGER_GREETER_TEST_COMPLETE"
        if greeter_only
        else "RYNIT_DISPLAY_MANAGER_REEXEC_TEST_COMPLETE"
        if desktop_reexec
        else "RYNIT_DISPLAY_MANAGER_TEST_COMPLETE"
    )
    success = (
        (lambda line: marker in line)
        if desktop_reexec
        else marker
    )
    report = supervise(args, serial, timeout, success=success, echo=echo)
    if (
        "shutdown_synced_ms" not in report
        or report.get("shutdown_forced") is not False
        or report.get("shutdown_root_read_only") is not True
        or report.get("managed_mounts_remaining") != 0
        or report.get("qemu_status") != 0
    ):
        raise RuntimeError("display-manager guest did not complete clean shutdown")
    text = ANSI.sub(b"", serial.read_bytes()).decode(errors="replace").replace("\r", "")
    if greeter_only:
        ready = display_manager_readiness(text, greeter_only=True)
        if not ready:
            raise RuntimeError("display-manager guest did not report an active greeter and Xorg")
        report.update(target="display-manager-lab.target", login_mode="interactive greeter",
                      sddm_pid=int(ready.group(1)), greeter_pid=int(ready.group(2)),
                      xorg_pid=int(ready.group(3)),
                      virtual_graphics="QEMU emulated bochs-display; headless; no physical GPU or passthrough",
                      frame_capture=False)
        serial.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
        return report
    marker = display_manager_readiness(text)
    if not marker:
        raise RuntimeError("display-manager guest did not report greeter and Wayland session evidence")
    keys = ("sddm_pid", "greeter_pid", "xorg_pid", "user_manager_pid", "session_id", "sddm_pss_kib")
    report.update({key: (None if key == "greeter_pid" and value == "autologin"
                         else int(value) if key != "session_id" else value)
                   for key, value in zip(keys, marker.groups(), strict=True)})
    report["target"] = "display-manager-lab.target"
    report["login_mode"] = "autologin" if report["greeter_pid"] is None else "interactive greeter"
    report["virtual_graphics"] = "QEMU emulated bochs-display; headless; no physical GPU or passthrough"
    report["frame_capture"] = False
    if desktop_reexec:
        reexec = display_manager_reexec_readiness(text)
        if reexec is None:
            raise RuntimeError(
                "SDDM desktop session did not verify PID 1 and session identities across re-execution"
            )
        report["desktop_reexec_verified"] = True
        report["reexec_system_service_processes"] = int(reexec.group(1))
        report["target"] = target
    serial.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))
    return report
def verify_restart_storm(console):
    text = console if isinstance(console, str) else console.decode(errors="replace")
    text = ANSI.sub(b"", text.encode()).decode(errors="replace").replace("\r", "")
    marker = re.compile(
        r"(?<!\S)RYNIT_RESTART_STORM_VERIFIED units=(\d+) retries_each=(\d+) "
        r"manager_responsive=1 pid1_fds_stable=1 pid1_same=1 "
        r"memory_pressure=1 memory_psi_delta_us=(\d+)(?=\s|$)"
    )
    matches = marker.findall(text)
    if len(matches) != 1:
        raise RuntimeError("restart storm did not produce exactly one complete manager-responsiveness record")
    units, retries, memory_psi_delta = map(int, matches[0])
    if units != 8 or retries != 6:
        raise RuntimeError("restart storm record has unexpected service count or retry budget")
    if memory_psi_delta <= 0:
        raise RuntimeError("restart storm record has no measured memory-pressure stall")
    return {"units": units, "retries_each": retries, "manager_responsive": True,
            "pid1_fds_stable": True, "pid1_same": True,
            "memory_pressure": True, "memory_psi_delta_us": memory_psi_delta}


def verify_reload_config_recovery(console):
    text = console if isinstance(console, str) else console.decode(errors="replace")
    text = ANSI.sub(b"", text.encode()).decode(errors="replace").replace("\r", "")
    diagnostic = re.compile(r"(?<!\S)RYNIT_RELOAD_CONFIG_DIAGNOSTIC unknown_directive=1(?=\s|$)")
    if len(diagnostic.findall(text)) != 1:
        raise RuntimeError("malformed directive diagnostic was not verified exactly once")
    marker = re.compile(
        r"(?<!\S)RYNIT_RELOAD_CONFIG_RECOVERY invalid_rejected=1 prior_active=1 "
        r"pid_preserved=1 repaired_reload=1 repaired_unit_active=1(?=\s|$)"
    )
    if len(marker.findall(text)) != 1:
        raise RuntimeError("malformed configuration reload recovery record is missing, duplicated, or invalid")
    return {"malformed_config_rejected": True, "malformed_directive_diagnostic": True,
            "prior_service_active": True,
            "prior_service_pid_preserved": True, "repaired_config_reloaded": True,
            "repaired_unit_activated": True}


def verify_endurance_samples(console):
    samples = re.findall(
        r"^(?:.* login: )?RYNIT_ENDURANCE_SAMPLE sample=(\d{2}) fds=(\d+) rss_kib=(\d+) pss_kib=(\d+) threads=(\d+)$",
        console,
        re.MULTILINE,
    )
    if [int(row[0]) for row in samples] != list(range(1, 61)):
        raise RuntimeError("endurance test did not record all 60 samples")
    fd_counts = {int(row[1]) for row in samples}
    if len(fd_counts) != 1:
        raise RuntimeError("PID 1 file descriptor count changed during the endurance run")
    values = [[int(value) for value in row[2:]] for row in samples]
    if any(not rss or not pss or threads != 1 for rss, pss, threads in values):
        raise RuntimeError("invalid PID 1 memory or thread measurement")
    rss = [row[0] for row in values]
    pss = [row[1] for row in values]
    if max(rss) > rss[0] + 8192 or max(pss) > pss[0] + 8192:
        raise RuntimeError("PID 1 memory exceeded the 8 MiB growth bound")
    summary = re.search(
        r"^RYNIT_ENDURANCE_SUMMARY samples=60 baseline_fds=(\d+) final_fds=(\d+) "
        r"baseline_rss_kib=(\d+) max_rss_kib=(\d+) final_rss_kib=(\d+) "
        r"baseline_pss_kib=(\d+) max_pss_kib=(\d+) final_pss_kib=(\d+) lifecycle_runs=610$",
        console,
        re.MULTILINE,
    )
    if summary:
        if summary[1] != summary[2]:
            raise RuntimeError("PID 1 file descriptor count did not return to baseline")
        baseline_rss, max_rss = int(summary[3]), int(summary[4])
        baseline_pss, max_pss = int(summary[6]), int(summary[7])
        if max_rss > baseline_rss + 8192 or max_pss > baseline_pss + 8192:
            raise RuntimeError("PID 1 memory exceeded the 8 MiB growth bound")
    return {
        "endurance_samples": len(samples),
        "endurance_lifecycle_runs": 610,
        "endurance_pid1_fds": next(iter(fd_counts)),
        "endurance_pid1_rss_kib": {"first": rss[0], "maximum": max(rss), "last": rss[-1]},
        "endurance_pid1_pss_kib": {"first": pss[0], "maximum": max(pss), "last": pss[-1]},
        "endurance_summary_complete": summary is not None,
    }


def verify_memory_profile(console):
    maps = re.findall(
        r"^RYNIT_PID1_MAP name=(\S+) rss_kib=(\d+) pss_kib=(\d+)$",
        console,
        re.MULTILINE,
    )
    if not maps:
        raise RuntimeError("PID 1 memory profile contains no mapping records")
    summaries = re.findall(
        r"^RYNIT_PID1_MAP_SUMMARY maps=(\d+) rss_kib=(\d+) pss_kib=(\d+)$",
        console,
        re.MULTILINE,
    )
    rollups = re.findall(
        r"^RYNIT_PID1_ROLLUP rss_kib=(\d+) pss_kib=(\d+)$",
        console,
        re.MULTILINE,
    )
    if len(summaries) != 1 or len(rollups) != 1:
        raise RuntimeError("PID 1 memory profile is missing its map summary or smaps rollup")
    map_count, map_rss, map_pss = map(int, summaries[0])
    rollup_rss, rollup_pss = map(int, rollups[0])
    if map_count != len(maps):
        raise RuntimeError("PID 1 memory profile is missing mapping records")
    summed_rss = sum(int(row[1]) for row in maps)
    summed_pss = sum(int(row[2]) for row in maps)
    tolerance = max(2, map_count)
    if abs(summed_rss - map_rss) > 1 or abs(summed_pss - map_pss) > 1:
        raise RuntimeError("PID 1 memory map totals do not match the emitted summary")
    if abs(map_rss - rollup_rss) > tolerance or abs(map_pss - rollup_pss) > tolerance:
        raise RuntimeError("PID 1 memory map totals do not match smaps_rollup")
    if rollup_rss <= 0 or rollup_pss <= 0:
        raise RuntimeError("PID 1 memory profile reported empty resident memory")
    return {
        "pid1_mapping_count": map_count,
        "pid1_rss_kib": rollup_rss,
        "pid1_pss_kib": rollup_pss,
        "pid1_mappings": [
            {"name": name, "rss_kib": int(rss), "pss_kib": int(pss)}
            for name, rss, pss in maps
        ],
    }


def desktop_resources(captured, report, *, expected_schedule="static", require_profile=False, trained=False):
    text = clean_terminal(captured).decode(errors="replace")
    lines = text.splitlines()
    graph = None
    marker = "RYNIT_DESKTOP_GRAPH "
    for index, line in enumerate(lines):
        marker_at = line.find(marker)
        if marker_at < 0:
            continue
        candidates = [line[marker_at + len(marker):].lstrip()]
        for following in lines[index + 1:]:
            if "RYNIT_DESKTOP_READY" in following:
                break
            candidates.append(following.lstrip())
        decoder = json.JSONDecoder()
        for candidate in candidates:
            if not candidate.startswith("{"):
                continue
            try:
                graph, _ = decoder.raw_decode(candidate)
            except json.JSONDecodeError:
                continue
            break
        if graph is not None:
            break
    if graph is None:
        raise ValueError("the desktop service graph report was missing or corrupted")
    target = next(unit for unit in graph["units"] if unit["unit"] == "labwc-session.target")
    if target["state"] != "active" or not isinstance(target["ready_ms"], int):
        raise ValueError("the labwc target never became active")
    processes = {}
    for line in lines:
        if resource := DESKTOP_RESOURCE.match(line):
            role, pid, rss, pss, threads = resource.groups()
            if role in processes or not all(int(value) > 0 for value in (pid, rss, pss, threads)):
                raise ValueError("duplicate or invalid desktop process measurement")
            processes[role] = {"pid": int(pid), "rss_kib": int(rss), "pss_kib": int(pss), "threads": int(threads)}
    core = {"rynit", "dbus", "labwc", "pipewire", "wireplumber"}
    optional = {"polkit-agent"}
    if processes.keys() not in (core, core | optional):
        raise ValueError("the desktop process measurements are incomplete")
    if len({entry["pid"] for entry in processes.values()}) != len(processes):
        raise ValueError("desktop process identity is ambiguous")
    report["desktop_manager_ready_ms"] = target["ready_ms"]
    report["desktop_processes"] = processes
    report["desktop_rss_kib"] = sum(entry["rss_kib"] for entry in processes.values())
    report["desktop_pss_kib"] = sum(entry["pss_kib"] for entry in processes.values())
    report["desktop_threads"] = sum(entry["threads"] for entry in processes.values())
    report["desktop_teardown_ms"] = report["desktop_shutdown_ms"] - report["desktop_shutdown_begin_ms"]
    # Another guest process can write to the same serial stream without a
    # trailing newline. Search the complete stream so that an interleaved
    # D-Bus diagnostic cannot hide this independent readiness record.
    scheduler = re.search(r"RYNIT_DESKTOP_SCHEDULER policy=(static|adaptive) estimates=(\d+)", text)
    if scheduler is None or scheduler[1] != expected_schedule:
        raise ValueError("user manager did not report the requested desktop scheduler policy")
    report["desktop_scheduler"] = scheduler[1]
    report["desktop_estimates"] = int(scheduler[2])
    if require_profile and report["desktop_estimates"] < 2:
        raise ValueError("adaptive desktop manager did not use a trained profile")
    if trained:
        profile = re.search(
            r"RYNIT_DESKTOP_SCHEDULER_PROFILE Recorded ([1-9]\d*) startup durations "
            r"for desktop-test\.target \(([1-9]\d*) CPUs, ([1-9]\d*) jobs\)",
            text,
        )
        if profile is None:
            raise ValueError("desktop user manager did not save its startup samples")
        report["desktop_samples_recorded"] = int(profile[1])
        report["desktop_training_cpus"] = int(profile[2])
        report["desktop_training_jobs"] = int(profile[3])


def main():
    require_vm_state_storage()
    STATE.mkdir(parents=True, exist_ok=True)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--memory", type=int, default=4096, help="guest MiB")
    parser.add_argument("--cpus", type=int, default=4, help="guest vCPUs")
    parser.add_argument("--timeout", type=int, default=45, help="test timeout in seconds")
    parser.add_argument("--verbose", action="store_true", help="mirror serial output")
    commands = parser.add_subparsers(dest="command", required=True)
    install = commands.add_parser("provision")
    install.add_argument("--iso", type=Path, default=STATE / "artix.iso")
    install.add_argument("--output", type=Path, default=BASE)
    systemd = commands.add_parser("prepare-systemd", help="provision an isolated Arch comparison disk")
    systemd.add_argument("--base", type=Path, default=IMAGE)
    systemd.add_argument("--output", type=Path, required=True)
    busybox = commands.add_parser("prepare-busybox", help="provision an isolated Arch BusyBox init fixture")
    busybox.add_argument("--base", type=Path, default=STATE / "arch.compare-systemd-r3.qcow2")
    busybox.add_argument("--output", type=Path, required=True)
    sysvinit = commands.add_parser("prepare-sysvinit", help="build a pinned SysVinit console fixture in an Arch overlay")
    sysvinit.add_argument("--base", type=Path, default=STATE / "arch.compare-systemd-r3.qcow2")
    sysvinit.add_argument("--source", type=Path, default=STATE / "sysvinit-3.18.tar.xz")
    sysvinit.add_argument("--output", type=Path, required=True)
    shepherd = commands.add_parser("prepare-shepherd", help="build a pinned GNU Shepherd console fixture in an Arch overlay")
    shepherd.add_argument("--base", type=Path, default=STATE / "arch.compare-systemd-r3.qcow2")
    shepherd.add_argument("--shepherd-source", type=Path, default=STATE / "shepherd-1.0.9.tar.gz")
    shepherd.add_argument("--fibers-source", type=Path, default=STATE / "fibers-1.3.0.tar.gz")
    shepherd.add_argument("--resume", action="store_true", help="retry fixture preparation in its existing pending overlay")
    shepherd.add_argument("--output", type=Path, required=True)
    finit = commands.add_parser("prepare-finit", help="build pinned Finit 4.17 in an isolated Arch console overlay")
    finit.add_argument("--base", type=Path, default=STATE / "arch.compare-systemd-r3.qcow2")
    finit.add_argument("--finit-source", type=Path, default=STATE / "finit-4.17.tar.gz")
    finit.add_argument("--libite-source", type=Path, default=STATE / "libite-2.6.2.tar.xz")
    finit.add_argument("--libuev-source", type=Path, default=STATE / "libuev-2.4.1.tar.xz")
    finit.add_argument("--resume", action="store_true", help="resume preparation in the existing pending overlay")
    finit.add_argument("--output", type=Path, required=True)
    finit_refresh = commands.add_parser(
        "refresh-finit-bootstrap",
        help="adapt unused tmpfiles rules and refresh the bootstrap in an existing Finit guest",
    )
    finit_refresh.add_argument("--base", type=Path, default=STATE / "arch.compare-finit-r1.qcow2")
    finit_refresh.add_argument("--output", type=Path, required=True)
    systemd_desktop = commands.add_parser(
        "prepare-systemd-desktop", help="provision an Arch-root headless desktop fixture"
    )
    systemd_desktop.add_argument("--base", type=Path, default=STATE / "arch-r68-systemd.qcow2")
    systemd_desktop.add_argument(
        "--output", type=Path, default=STATE / "arch-r68-systemd-desktop.qcow2"
    )
    systemd_desktop.add_argument(
        "--resume", action="store_true",
        help="reuse the output's pending overlay after verifying its backing image",
    )
    deployment = commands.add_parser("deploy")
    build = deployment.add_mutually_exclusive_group()
    build.add_argument("--build-in-guest", action="store_true")
    build.add_argument("--refresh-fixtures", action="store_true", help="update only lab units and test fixtures on a packaged base")
    build.add_argument(
        "--rebuild-artix-package", action="store_true",
        help="rebuild only rynit-artix in the guest using its installed, unchanged helper binary",
    )
    build.add_argument("--install-packages", type=Path,
                       help="install a complete set of saved Rynit packages inside the guest")
    build.add_argument("--install-optional-packages", type=Path,
                       help="install saved optional Rynit packages without reinstalling core packages")
    deployment.add_argument("--with-extras", nargs="?", const="all", choices=["all", "compat", "migrate", "gaming", "artix"],
                            help="build and install all optional packages or one named package in this guest")
    deployment.add_argument("--debug-manager-audit", action="store_true",
                            help="build the core Artix package with release debug assertions for descriptor-audit testing")
    deployment.add_argument("--epoll-diagnostics", action="store_true",
                            help="build Rynit with one-shot event-loop source counters for startup diagnosis")
    deployment.add_argument("--vm-reexec-test", action="store_true",
                            help="build or replay a test-only manager package set and stage PID 1 re-execution fixtures")
    deployment.add_argument("--manager-test", dest="manager_tests", action="append",
                            choices=MANAGER_TEST_FILTERS,
                            help="run one selected manager integration test in the Artix guest instead of a full package build; repeat for multiple tests")
    deployment.add_argument("--desktop-guest", action="store_true", help="install labwc and PipeWire test packages inside the guest")
    deployment.add_argument("--desktop-openrc", action="store_true",
                            help="stage OpenRC's native Artix desktop service graph for the desktop comparison")
    deployment.add_argument("--desktop-s6", action="store_true",
                            help="stage Artix's native s6 desktop service graph for the desktop comparison")
    deployment.add_argument("--desktop-runit", action="store_true",
                            help="stage Artix's native runit desktop service graph for the desktop comparison")
    deployment.add_argument("--compare-guest", action="store_true", help="stage the matched PID 1 workload without changing either GRUB entry")
    rival = deployment.add_mutually_exclusive_group()
    rival.add_argument("--compare-s6", dest="compare_rival", action="store_const", const="s6",
                       help="stage s6 and compile the matched service graph in the guest")
    rival.add_argument("--compare-openrc", dest="compare_rival", action="store_const", const="openrc",
                       help="stage OpenRC with the matched service graph in the guest")
    rival.add_argument("--compare-runit", dest="compare_rival", action="store_const", const="runit",
                       help="stage runit with the matched service graph in the guest")
    deployment.add_argument("--compare-candidate", type=Path, help="stage a candidate Rynit package's PID 1 executable for paired runs")
    deployment.add_argument("--compare-target-cpu", choices=("znver2",),
                            help="build a same-source Zen 2 comparison candidate inside the Artix guest")
    deployment.add_argument("--compare-allocator", choices=("mimalloc-secure",),
                            help="build an optional secure MiMalloc allocator candidate inside the Artix guest")
    deployment.add_argument("--compare-graph", action="store_true", help="precompile the matched workload for the graph cache comparison")
    deployment.add_argument("--compare-extra-units", type=int, default=0,
                            help="add inactive services to both sides of the graph cache comparison")
    output_format = deployment.add_mutually_exclusive_group()
    output_format.add_argument("--compress", action="store_true", help="compress the standalone QCOW2 output")
    output_format.add_argument("--linked", action="store_true", help="keep the backing image and save only changed QCOW2 blocks")
    deployment.add_argument("--base", type=Path, default=SOURCE_BASE)
    deployment.add_argument("--output", type=Path, default=IMAGE)
    export = commands.add_parser("export", help="export boot files and optional Rynit packages from an installed guest image")
    export.add_argument("--image", type=Path, required=True)
    export.add_argument("--packages", action="store_true", help="also export the guest's installed Rynit packages")
    export.add_argument("--verbose", action="store_true")
    smoke = commands.add_parser("test")
    smoke.add_argument("kind", choices=["smoke", "clone3", "reexec", "reexec-full-run", "reexec-child-exit", "reexec-handoff-manifest", "reexec-handoff-version", "reexec-failure", "reexec-rollback", "reexec-rollback-late", "reexec-config-race", "reexec-multi", "reexec-notify", "reexec-calendar", "reexec-path", "reexec-socket", "reexec-automount", "reexec-mount", "reexec-automount-active", "reexec-automount-refusal", "panic-recovery", "rollback", "grub", "dinit", "dinit-marker-failure", "dinit-migrate", "systemd-migrate", "logging", "shutdown-timeout", "syslog", "network", "wifi", "seatd", "polkit", "zram", "swapfile", "caps", "seccomp", "namespace", "luks", "graph", "gaming", "gamemode", "type-semantics", "condition-path", "environment-file", "memprofile", "reload", "isolation", "delegation", "activation", "socket", "sdlisten", "sdnotify", "launch", "mount", "automount", "forking", "fstab", "artix", "session", "restart-policies", "restart-delay", "fish-completions", "interactive", "desktop", "desktop-audio", "desktop-gaming", "desktop-reexec", "display-manager", "display-manager-greeter", "display-manager-reexec", "endurance"], default="smoke", nargs="?")
    smoke.add_argument("--image", type=Path)
    smoke.add_argument("--launch-mode", choices=("sync", "async"), help="select the launch mode for a direct Rynit service test")
    smoke.add_argument("--learn", action="store_true", help="enable boot-sample collection for the smoke command audit")
    smoke.add_argument("--supervisor", choices=("rynit", "dinit", "openrc", "s6", "runit", "systemd"), default="rynit",
                       help="select the system supervisor for the desktop readiness test")
    boot = commands.add_parser("boot")
    boot.add_argument("--image", type=Path, default=IMAGE)
    extract = commands.add_parser("extract-kernel")
    extract.add_argument("--image", type=Path, default=SOURCE_BASE)
    extract.add_argument("--packages", action="store_true")
    options = parser.parse_args()
    if options.cpus < 1 or options.memory < 1024 or options.timeout < 1:
        parser.error("expected at least 1 CPU, 1024 MiB and a positive timeout")
    if os.geteuid() == 0:
        parser.error("run the QEMU lab as an unprivileged user")
    try:
        if options.command == "prepare-systemd":
            return prepare_systemd(options)
        if options.command == "prepare-busybox":
            return prepare_busybox(options)
        if options.command == "prepare-sysvinit":
            return prepare_sysvinit(options)
        if options.command == "prepare-shepherd":
            return prepare_shepherd(options)
        if options.command == "prepare-finit":
            return prepare_finit(options)
        if options.command == "refresh-finit-bootstrap":
            return refresh_finit_bootstrap(options)
        if options.command == "prepare-systemd-desktop":
            return prepare_systemd_desktop(options)
        if options.command == "provision": provision(options)
        elif options.command == "deploy": deploy(options)
        elif options.command == "export":
            image = options.image.resolve()
            if not image.is_file() or not is_state_child(image):
                raise RuntimeError("export image must exist inside the configured VM state directory")
            export_from_guest(image, image, packages=options.packages,
                              memory=options.memory, cpus=options.cpus,
                              timeout=max(options.timeout, 120), verbose=options.verbose)
        elif options.command == "test": test(options)
        elif options.command == "boot": run(qemu(options.image, options.memory, options.cpus, snapshot=True))
        else: extract_kernel(options.image, packages=options.packages)
    except (OSError, RuntimeError, subprocess.SubprocessError, ValueError) as error:
        print(f"lab: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
