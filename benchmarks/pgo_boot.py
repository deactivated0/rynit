#!/usr/bin/env python3
"""Train LLVM PGO from a matched Artix boot and export its profile safely."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "vm"))
import lab  # noqa: E402


def run(args, **kwargs):
    environment = kwargs.pop("env", None) or lab.env()
    return subprocess.run(args, check=True, env=environment, cwd=lab.ROOT, **kwargs)


def sha256(path):
    with path.open("rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", type=Path, required=True,
                        help="packaged Artix image with Rynit and Dinit recovery")
    parser.add_argument("--raw-dir", type=Path, required=True,
                        help="directory for the cargo instrumented build's profile data")
    parser.add_argument("--profile", type=Path, required=True,
                        help="merged .profdata output path")
    parser.add_argument("--cpus", type=int, default=4)
    parser.add_argument("--memory", type=int, default=4096)
    parser.add_argument("--timeout", type=int, default=90)
    options = parser.parse_args()
    image = options.image.resolve()
    if not image.is_file() or not lab.is_state_child(image):
        parser.error("--image must be an existing image directly in RYNIT_LAB_STATE")
    if min(options.cpus, options.memory, options.timeout) < 1:
        parser.error("CPU, memory and timeout must be positive")
    if options.profile.exists():
        parser.error("refusing to overwrite the requested profile output")

    try:
        options.raw_dir = lab.require_vm_storage_path(options.raw_dir, "PGO VM profile data")
        options.profile = lab.require_vm_storage_path(options.profile, "PGO VM profile data")
        target = lab.require_vm_storage_path(
            os.environ.get("RYNIT_PGO_TARGET", lab.STATE / "target-pgo-generate"),
            "PGO VM build cache",
        )
    except RuntimeError as error:
        parser.error(str(error))

    options.raw_dir.mkdir(parents=True, exist_ok=True)
    build_env = lab.env()
    build_env["CARGO_TARGET_DIR"] = str(target)
    build_env["RYNIT_PGO_RAW_DIR"] = str(options.raw_dir.resolve())
    run([str(lab.ROOT / "scripts/build.sh"), "pgo-generate"], env=build_env)
    binary = target / "release/rynit"
    if not binary.is_file():
        raise RuntimeError("instrumented Rynit binary was not produced")

    stamp = f"{os.getpid()}-{time.time_ns()}"
    deployed = lab.STATE / f"artix-pgo-training-{stamp}.qcow2"
    installed_dir = lab.STATE / "installed" / deployed.name
    with lab.guest_test_artifacts("pgo-training-") as workspace:
        package_root = workspace / "package"
        (package_root / "usr/bin").mkdir(parents=True)
        shutil.copy2(binary, package_root / "usr/bin/rynit")
        package = workspace / "candidate.pkg.tar"
        run(["bsdtar", "-cf", str(package), "-C", str(package_root), "usr/bin/rynit"])

        deploy_env = lab.env()
        # Reuse the existing workspace artifacts for the short fixture build.
        deploy_env["CARGO_TARGET_DIR"] = str(lab.ROOT / "target")
        run([sys.executable, str(lab.ROOT / "vm/lab.py"), "--timeout", str(options.timeout),
             "--cpus", str(options.cpus), "--memory", str(options.memory), "deploy",
             "--compare-guest", "--compare-candidate", str(package), "--base", str(image),
             "--output", str(deployed), "--linked"], env=deploy_env)

        profile_disk = workspace / "profile.ext4"
        with profile_disk.open("wb") as handle:
            handle.truncate(128 * 1024 * 1024)
        run(["mkfs.ext4", "-q", "-F", "-L", "RYNIT_PGO", str(profile_disk)])
        diagnostics = workspace / "training.diagnostics"
        log = workspace / "training.serial"
        callback_log = workspace / "poweroff-callback.log"
        socket_path = workspace / "poweroff.sock"
        command = lab.qemu(deployed, options.memory, options.cpus, snapshot=True)
        command += ["-drive", f"if=virtio,format=raw,file={profile_disk},cache=none",
                    "-chardev", f"socket,id=poweroff,path={socket_path},server=on,wait=off",
                    "-serial", "chardev:poweroff", "-serial", f"file:{diagnostics}"]
        extra = ("rynit.compare=rynit rynit.target=compare-shutdown.target "
                 "rynit.compare_shutdown=1 rynit.compare_build=candidate "
                 "rynit.compare_profile_dump=1")
        args = lab.guest_kernel(command, "init=/usr/lib/rynit/guest-compare-init.sh",
                                extra, image=deployed)

        callback_attempts = 0

        def request_poweroff():
            nonlocal callback_attempts
            callback_attempts += 1
            try:
                text = lab.ANSI.sub(b"", log.read_bytes()).decode(errors="replace")
            except OSError:
                return False
            if "RYNIT_PGO_PROFILE_DUMP_COMPLETE" not in text:
                if callback_attempts == 1:
                    callback_log.write_text("login observed before profile marker\n")
                return False
            callback_log.write_text(
                f"profile marker observed on callback attempt {callback_attempts}; sending P\n"
            )
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as connection:
                connection.settimeout(2)
                connection.connect(str(socket_path))
                connection.sendall(b"P")
            callback_log.write_text("profile marker observed; sent P\n")
            return True

        report = lab.supervise(args, log, options.timeout, after_login=request_poweroff)
        diagnostics_text = lab.ANSI.sub(b"", diagnostics.read_bytes()).decode(errors="replace")
        console_text = lab.ANSI.sub(b"", log.read_bytes()).decode(errors="replace")
        if "RYNIT_PGO_PROFILE_DUMP_COMPLETE" not in console_text:
            raise RuntimeError(f"instrumented manager did not flush its profile: {report}")
        if report.get("error") or report.get("shutdown_forced") or not report.get("shutdown_root_read_only"):
            raise RuntimeError(f"PGO training VM did not shut down cleanly: {report}")
        if not re.search(r"RYNIT_COMPARE_READY manager=rynit .* build=candidate", diagnostics_text):
            raise RuntimeError("training workload did not reach its validated readiness marker")

        raw = workspace / "rynit-1.profraw"
        run(["debugfs", "-R", f"dump /rynit-1.profraw {raw}", str(profile_disk)],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        if not raw.is_file() or raw.stat().st_size == 0:
            raise RuntimeError("the guest did not persist a nonempty raw profile")
        options.profile.parent.mkdir(parents=True, exist_ok=True)
        raw_output = options.profile.with_suffix(".profraw")
        if raw_output.exists():
            raise RuntimeError("refusing to overwrite the requested raw profile output")
        shutil.copy2(raw, raw_output)
        shutil.copy2(log, options.profile.with_suffix(".serial"))
        shutil.copy2(diagnostics, options.profile.with_suffix(".diagnostics"))
        merged = options.profile.with_name(f".{options.profile.name}.{stamp}.partial")
        run(["llvm-profdata", "merge", "-o", str(merged), str(raw)])
        stats = subprocess.check_output(["llvm-profdata", "show", "--counts", str(merged)],
                                        text=True, env=lab.env())
        if "Total functions:" not in stats:
            raise RuntimeError("merged profile has no usable function counters")
        os.replace(merged, options.profile)
        evidence = {
            "image": str(image),
            "image_sha256": sha256(image),
            "guest_cpus": options.cpus,
            "guest_memory_mib": options.memory,
            "workload": "matched Artix console comparison target and login readiness",
            "manager": "instrumented current-source Rynit",
            "clean_shutdown": True,
            "raw_profile_bytes": raw.stat().st_size,
            "raw_profile": str(raw_output),
            "merged_profile": str(options.profile),
            "merged_profile_bytes": options.profile.stat().st_size,
            "llvm_profdata_summary": stats.strip(),
        }
        options.profile.with_suffix(options.profile.suffix + ".json").write_text(
            json.dumps(evidence, indent=2) + "\n"
        )
        print(json.dumps(evidence, indent=2))

    deployed.unlink(missing_ok=True)
    shutil.rmtree(installed_dir, ignore_errors=True)
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, RuntimeError, subprocess.CalledProcessError, ValueError) as error:
        print(f"boot PGO training failed: {error}", file=sys.stderr)
        raise SystemExit(1)
