#!/usr/bin/env python3
"""Build portable and boot-PGO Rynit, stage a matched Artix image, and compare."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "vm"))
import lab  # noqa: E402


def run(args, *, env=None, **kwargs):
    return subprocess.run(args, check=True, env=env or lab.env(), cwd=lab.ROOT, **kwargs)


def sha256(path):
    with path.open("rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", type=Path, required=True,
                        help="Artix image directly in RYNIT_LAB_STATE")
    parser.add_argument("--profile", type=Path, required=True, help="merged boot-trained LLVM profile")
    parser.add_argument("--output", type=Path, required=True, help="new result directory")
    parser.add_argument("--pairs", type=int, default=30)
    parser.add_argument("--cpus", type=int, default=4)
    parser.add_argument("--memory", type=int, default=4096)
    parser.add_argument("--timeout", type=int, default=60)
    parser.add_argument("--target-dir", type=Path, default=lab.STATE / "target-pgo-compare",
                        help="Cargo target directory for the PGO binary (must be on Games2)")
    options = parser.parse_args()
    image = options.image.resolve()
    profile = options.profile.resolve()
    try:
        output = lab.require_vm_storage_path(options.output, "PGO VM benchmark output")
        profile = lab.require_vm_storage_path(profile, "PGO VM profile data")
        target_dir = lab.require_vm_storage_path(options.target_dir, "PGO VM build cache")
    except RuntimeError as error:
        parser.error(str(error))
    if not image.is_file() or not lab.is_state_child(image):
        parser.error("--image must be an existing image directly in RYNIT_LAB_STATE")
    if not profile.is_file():
        parser.error("--profile must be an existing merged LLVM profile")
    if min(options.pairs, options.cpus, options.memory, options.timeout) < 1:
        parser.error("pairs, CPUs, memory and timeout must be positive")
    if output.exists():
        parser.error("--output must be a new directory")
    output.mkdir(parents=True)

    base_env = lab.env()
    portable_target = lab.ROOT / "target"
    portable_env = dict(base_env, CARGO_TARGET_DIR=str(portable_target))
    run(["cargo", "build", "--offline", "--locked", "--release", "-p", "rynit", "--bin", "rynit"],
        env=portable_env)
    portable = portable_target / "release/rynit"

    stamp = f"{os.getpid()}-{time.time_ns()}"
    deployed = lab.STATE / f"artix-pgo-compare-{stamp}.qcow2"
    installed_dir = lab.STATE / "installed" / deployed.name
    work = Path(tempfile.mkdtemp(prefix="pgo-compare-", dir=lab.vm_temp_dir()))
    try:
        pgo_env = dict(base_env, CARGO_TARGET_DIR=str(target_dir),
                       RYNIT_PGO_DATA=str(profile))
        run([str(lab.ROOT / "scripts/build.sh"), "pgo-use"], env=pgo_env)
        pgo = target_dir / "release/rynit"
        if not portable.is_file() or not pgo.is_file():
            raise RuntimeError("portable or PGO-use executable is missing")

        package_root = work / "candidate"
        (package_root / "usr/bin").mkdir(parents=True)
        shutil.copy2(pgo, package_root / "usr/bin/rynit")
        package = work / "candidate.pkg.tar"
        run(["bsdtar", "-cf", str(package), "-C", str(package_root), "usr/bin/rynit"])
        deploy_env = dict(base_env, CARGO_TARGET_DIR=str(portable_target))
        run([sys.executable, str(lab.ROOT / "vm/lab.py"), "--cpus", str(options.cpus),
             "--memory", str(options.memory), "--timeout", str(options.timeout), "deploy",
             "--compare-guest", "--compare-candidate", str(package), "--base", str(image),
             "--output", str(deployed), "--linked"], env=deploy_env)

        seed_dir = work / "portable-reference"
        seed_dir.mkdir()
        seed = lab.mkseed(seed_dir, lambda stage: shutil.copy2(portable, stage / "rynit"))
        guest = lab.guest_kernel(
            lab.qemu(deployed, options.memory, options.cpus, seed=seed, snapshot=False),
            "init=/usr/bin/bash", image=deployed,
        )
        install_command = (
            "mkdir -p /run/seed && mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/seed "
            "&& install -m755 /run/seed/rynit /usr/bin/rynit && umount /run/seed && sync "
            "&& echo RYNIT_PGO_REFERENCE_INSTALLED "
            "&& exec /usr/lib/initcpio/busybox poweroff -f"
        )
        install_log = work / "reference-install.serial"
        installed = lab.supervise(guest, install_log, options.timeout,
                                  inject=install_command, success="RYNIT_PGO_REFERENCE_INSTALLED")
        if installed.get("error") or installed.get("qemu_status") != 0 or not installed.get("success_ms"):
            raise RuntimeError(f"could not stage the portable reference binary: {installed}")

        runs = work / "runs"
        compare_env = dict(base_env, RYNIT_BENCHMARK_RUNS=str(runs))
        run([sys.executable, str(lab.ROOT / "benchmarks/compare.py"), "--image", str(deployed),
             "--builds", "--pairs", str(options.pairs), "--cpus", str(options.cpus),
             "--memory", str(options.memory), "--timeout", str(options.timeout)], env=compare_env)
        run_dirs = sorted(runs.glob("compare-*"))
        if len(run_dirs) != 1:
            raise RuntimeError("comparison did not produce exactly one complete run directory")
        paired = run_dirs[0]
        summary = json.loads((paired / "summary.json").read_text())
        if summary["completed_pairs"] != options.pairs or any(summary["failed_attempts"].values()):
            raise RuntimeError(f"paired comparison was incomplete: {summary}")

        inputs = output / "inputs"
        inputs.mkdir()
        shutil.copy2(portable, inputs / "rynit-portable")
        shutil.copy2(pgo, inputs / "rynit-pgo")
        shutil.copy2(profile, inputs / "boot.profdata")
        shutil.copytree(paired, output / "pairs")
        (output / "staging.json").write_text(json.dumps({
            "portable_reference_install": installed,
            "comparison_image": str(deployed),
            "comparison_image_sha256": sha256(deployed),
            "base_image": str(image),
            "base_image_sha256": sha256(image),
        }, indent=2) + "\n")
        metadata = {
            "portable_sha256": sha256(portable),
            "portable_bytes": portable.stat().st_size,
            "pgo_sha256": sha256(pgo),
            "pgo_bytes": pgo.stat().st_size,
            "profile_sha256": sha256(profile),
            "profile_bytes": profile.stat().st_size,
            "pairs": options.pairs,
            "paired_summary": summary,
        }
        (output / "metadata.json").write_text(json.dumps(metadata, indent=2) + "\n")
        checksums = []
        for path in sorted(file for file in output.rglob("*") if file.is_file()):
            checksums.append(f"{sha256(path)}  {path.relative_to(output)}\n")
        (output / "SHA256SUMS").write_text("".join(checksums))
        print(json.dumps(metadata, indent=2))
    except BaseException:
        print(f"Preserving PGO comparison workspace at {work}", file=sys.stderr)
        raise
    else:
        deployed.unlink(missing_ok=True)
        shutil.rmtree(installed_dir, ignore_errors=True)
        shutil.rmtree(work)
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, RuntimeError, subprocess.CalledProcessError, ValueError) as error:
        print(f"boot PGO comparison failed: {error}", file=sys.stderr)
        raise SystemExit(1)
