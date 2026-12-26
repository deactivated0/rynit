#!/usr/bin/env python3
"""Train and compare Rynit boot scheduling policies in matched KVM guests."""

import argparse
import json
from pathlib import Path
import platform
import random
import re
import statistics
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "vm"))
import lab  # noqa: E402
from boot import describe, hash_cache_report, image_chain, sha256  # noqa: E402

PRESSURE = ("idle", "cpu", "memory", "storage")
POLICIES = ("static", "adaptive")
TARGET = "schedule-lab.target"
READY = r"RYNIT_READY target={target}.*?scheduler=(static|adaptive) estimates=(\d+)"
LOAD = re.compile(r"RYNIT_SCHEDULE_PRESSURE pressure=(\w+) workers=(\d+)")
ADMISSION = re.compile(r"RYNIT_READY .*?jobs=(\d+) effective_jobs=(\d+) minimum_jobs=(\d+) .*?concurrency=(static|adaptive)")
MEMORY_PRESSURE = re.compile(r"RYNIT_MEMORY_PRESSURE some_total_delta_us=(\d+)")
TRAINED = re.compile(r"Recorded (\d+) startup durations for schedule-lab\.target")
WORK = {"schedule-work.target", "hostname.service", "loopback.service", "local-fs.service", "schedule-pressure.service", "schedule-report.service"}
WORK |= {f"schedule-{chain}{stage}.service" for chain in "abz" for stage in (1, 2, 3)}


def save(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n")


def image_reference(image):
    return str(image.relative_to(lab.ROOT)) if image.is_relative_to(lab.ROOT) else str(image)


def boot(image, disk, options, mode, policy, log, *, training=False, fallback=False,
         target=TARGET, work=WORK, storage_jobs=None, qemu_args=None, on_start=None, jobs=None,
         concurrency=None, ignore_fatal=False):
    args = qemu_args if qemu_args is not None else lab.qemu(disk, options.memory, options.cpus, snapshot=not training)
    extra = [f"rynit.target={target}", "rynit.learn=1", f"rynit.jobs={options.jobs if jobs is None else jobs}",
             f"rynit.schedule={policy}", f"rynit.scheduler-pressure={mode}",
             f"rynit.concurrency={options.concurrency if concurrency is None else concurrency}"]
    if training:
        extra.append("rynit.scheduler-train=1")
    if storage_jobs is not None:
        extra.append(f"rynit.storage-jobs={storage_jobs}")
    args = lab.guest_kernel(args, "init=/usr/bin/rynit", " ".join(extra), image=image)
    try:
        result = lab.supervise(args, log, options.timeout, success="RYNIT_SCHEDULE_TEST_COMPLETE",
                               on_start=on_start, ignore_fatal=ignore_fatal)
    except RuntimeError as failure:
        record = log.with_suffix(".json")
        result = json.loads(record.read_text()) if record.exists() else {"error": str(failure)}
    text = log.read_text(errors="replace")
    readiness = re.search(READY.format(target=re.escape(target)), text)
    pressure = LOAD.search(text)
    trained = TRAINED.search(text)
    admission = ADMISSION.search(text)
    result.update(requested=policy, pressure=mode, training=training,
                  concurrency=options.concurrency if concurrency is None else concurrency)
    errors = [result["error"]] if result.get("error") else []
    if readiness:
        effective, estimates = readiness.groups()
        result.update(effective=effective, estimates=int(estimates))
        expected = "static" if fallback else policy
        if effective != expected or (expected == "adaptive" and int(estimates) < 9):
            errors.append("guest did not use the requested policy and learned workload estimates")
    else:
        errors.append("missing scheduler readiness marker")
    if admission:
        maximum, effective_jobs, minimum_jobs, selected = admission.groups()
        result.update(maximum_jobs=int(maximum), effective_jobs=int(effective_jobs), minimum_jobs=int(minimum_jobs))
        if selected != result["concurrency"] or int(maximum) != (options.jobs if jobs is None else jobs):
            errors.append("guest did not report the requested concurrency policy and maximum")
    else:
        errors.append("missing concurrency readiness fields")
    if pressure:
        actual, workers = pressure.groups()
        result["pressure_workers"] = int(workers)
        expected = {"idle": 0, "cpu": min(options.cpus, 4), "memory": 1, "storage": 1}[mode]
        if actual != mode or int(workers) != expected:
            errors.append("guest did not activate the requested pressure workload")
    else:
        errors.append("missing pressure readiness marker")
    if mode == "memory":
        memory_pressure = MEMORY_PRESSURE.search(text)
        if memory_pressure:
            result["memory_psi_some_delta_us"] = int(memory_pressure[1])
            if result["memory_psi_some_delta_us"] <= 0:
                errors.append("memory pressure produced no measurable global PSI stalls")
        else:
            errors.append("missing memory PSI pressure measurement")
    if training and (not trained or int(trained[1]) < 9):
        errors.append("guest did not save the required training observations")
    if "shutdown_synced_ms" not in result:
        errors.append("guest did not reach synchronized shutdown")
    try:
        payload = text.split("RYNIT_SCHEDULE_REPORT_BEGIN", 1)[1].split("RYNIT_SCHEDULE_REPORT_END", 1)[0].strip()
        start = payload.index("{")
        timings, _ = json.JSONDecoder().raw_decode(payload, idx=start)
        active = {unit["unit"] for unit in timings["units"] if unit["state"] == "active" and unit["ready_ms"] is not None}
        if timings["target"] != target or not work.issubset(active):
            errors.append("not all required workload units reached readiness")
        result["units"] = timings["units"]
    except (IndexError, KeyError, TypeError, ValueError):
        errors.append("missing or invalid guest timing report")
    result["error"] = "; ".join(errors) if errors else None
    result["serial_log"] = log.name
    save(log.with_suffix(".json"), result)
    return result


def paired_delta(pairs, seed):
    if not pairs:
        return None
    differences = [pair["adaptive"]["target_ready_ms"] - pair["static"]["target_ready_ms"] for pair in pairs]
    rng = random.Random(seed)
    interval = sorted(statistics.median(rng.choices(differences, k=len(differences))) for _ in range(5000))
    return {
        "unit": "ms, adaptive minus static",
        "complete_pairs": len(differences),
        "median_difference_ms": statistics.median(differences),
        "bootstrap_median_interval_95_ms": [interval[125], interval[4874]],
        "adaptive_faster_pairs": sum(delta < 0 for delta in differences),
        "same_ms_pairs": sum(delta == 0 for delta in differences),
    }


def study(image, options, root):
    all_results = {}
    cache_dir = lab.STATE / "scheduler-study"
    cache_dir.mkdir(exist_ok=True)
    for mode in options.pressure:
        directory = root / mode
        directory.mkdir()
        trained = cache_dir / f"{root.name}-{mode}.qcow2"
        lab.run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", str(image), str(trained)])
        training = []
        for index in range(1, options.training + 1):
            result = boot(image, trained, options, mode, "static", directory / f"training-{index:02d}.serial", training=True,
                          storage_jobs=options.storage_jobs)
            training.append(result)
            save(directory / "training.json", training)
            print(f"{mode}: training {index}/{options.training} {result['error'] or 'ok'}", flush=True)
        if any(result["error"] for result in training):
            raise RuntimeError(f"training failed for {mode}; see {directory}")
        save(directory / "trained-image.json", {"image": image_reference(trained), "sha256": sha256(trained)})
        samples = []
        complete_pairs = []
        for pair_id in range(1, options.pairs + 1):
            results = {}
            order = POLICIES if pair_id % 2 else POLICIES[::-1]
            for policy in order:
                result = boot(image, trained, options, mode, policy, directory / f"{pair_id:03d}-{policy}.serial",
                              storage_jobs=options.storage_jobs)
                result["pair"] = pair_id
                results[policy] = result
                samples.append(result)
                save(directory / "samples.json", samples)
                status = result["error"] or f"{result['target_ready_ms']} ms"
                print(f"{mode}: pair {pair_id}/{options.pairs} {policy} {status}", flush=True)
            if all(not result["error"] for result in results.values()):
                complete_pairs.append(results)
        mode_result = {"attempts": len(samples), "failures": sum(bool(row["error"]) for row in samples)}
        for policy in POLICIES:
            valid = [row for row in samples if row["requested"] == policy and not row["error"]]
            mode_result[policy] = {key: describe([row[key] for row in valid]) for key in
                                   ("manager_init_ms", "target_ready_ms", "host_target_signal_ms")}
        mode_result["paired"] = paired_delta(complete_pairs, options.seed)
        all_results[mode] = mode_result
        save(root / "summary.json", all_results)
    return 0 if all(value["failures"] == 0 for value in all_results.values()) else 1


def verify_fallback(image, options, directory):
    with tempfile.TemporaryDirectory(prefix="schedule-fault-", dir=lab.STATE) as temp:
        disk = Path(temp) / "torn-profile.qcow2"
        lab.run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", str(image), str(disk)])
        args = lab.guest_kernel(lab.qemu(disk, options.memory, options.cpus), "init=/usr/bin/bash", image=image)
        suffix = f".{options.storage_jobs}s" if options.storage_jobs is not None else ""
        name = f"{TARGET}.{options.cpus}c.{options.jobs}j{suffix}.profile"
        command = (
            'test "$(cat /sys/class/dmi/id/product_name)" = RynitLab && '
            'test "$(findmnt -n -o SOURCE /)" = /dev/vda1 && '
            'umask 077 && mkdir -p /var/lib/rynit/scheduler && '
            f"printf '%s' torn-profile > /var/lib/rynit/scheduler/{name} && "
            'sync && mount -o remount,ro / && echo RYNIT_SCHEDULE_FAULT_PREPARED && '
            'exec /usr/lib/initcpio/busybox poweroff -f'
        )
        lab.supervise(args, directory / "fault-preparation.serial", options.timeout, inject=command,
                      success="RYNIT_SCHEDULE_FAULT_PREPARED")
        serial = directory / "fault-boot.serial"
        result = boot(image, disk, options, "idle", "adaptive", serial, fallback=True,
                      storage_jobs=options.storage_jobs)
        if "scheduling profile ignored" not in serial.read_text(errors="replace"):
            result["error"] = "missing corrupt-profile diagnostic"
        save(directory / "summary.json", result)
        print(json.dumps({key: value for key, value in result.items() if key != "units"}, indent=2))
        return 1 if result["error"] else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", type=Path, required=True)
    parser.add_argument("--pairs", type=int, default=30)
    parser.add_argument("--verify-fallback", action="store_true", help="verify a torn profile falls back to static scheduling in a disposable image")
    parser.add_argument("--training", type=int, default=3)
    parser.add_argument("--cpus", type=int, default=4)
    parser.add_argument("--memory", type=int, default=4096)
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("--concurrency", choices=("static", "adaptive"), default="static",
                        help="select fixed or PSI-aware service-start concurrency")
    parser.add_argument("--storage-jobs", type=int, help="train and test within this storage startup cap")
    parser.add_argument("--timeout", type=int, default=45)
    parser.add_argument("--seed", type=int, default=61)
    parser.add_argument("--pressure", choices=PRESSURE, nargs="+", default=PRESSURE)
    args = parser.parse_args()
    if not (args.pairs >= 1 and args.training >= 2 and args.cpus >= 1 and args.memory >= 1024
            and 1 <= args.jobs <= 64 and args.timeout >= 1):
        parser.error("expected positive run limits, at least two training boots, and a valid VM size")
    if args.storage_jobs is not None and not 1 <= args.storage_jobs <= args.jobs:
        parser.error("storage jobs must be between one and the total startup jobs")
    if len(set(args.pressure)) != len(args.pressure):
        parser.error("pressure modes must be unique")
    image = args.image.resolve()
    if not image.is_file() or not lab.is_state_child(image):
        parser.error("use a prepared guest image in vm/state")
    name = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime()) + f"-{time.time_ns() % 1_000_000_000:09d}"
    directory = lab.ROOT / "benchmarks" / "runs" / f"scheduler-{name}"
    directory.mkdir(parents=True)
    version = subprocess.check_output(["qemu-system-x86_64", "--version"], text=True, env=lab.env()).splitlines()[0]
    kernel, initramfs = lab.ensure_boot_files(image)
    disk_chain = image_chain(image)
    save(directory / "configuration.json", {
        "workload": "schedule-lab.target with identical chains every run",
        "modes": list(args.pressure), "fixed_jobs": args.jobs, "concurrency": args.concurrency,
        "storage_jobs": args.storage_jobs, "guest_vcpus": args.cpus,
        "guest_memory_mib": args.memory, "qemu": version, "host_kernel": platform.release(),
        "cpu_model": next((row.split(":", 1)[1].strip() for row in Path("/proc/cpuinfo").read_text().splitlines() if row.startswith("model name")), None),
        "base_image": image_reference(image),
        "base_sha256": sha256(image),
        "disk_chain": disk_chain,
        "kernel_sha256": sha256(kernel), "initramfs_sha256": sha256(initramfs),
        "disk_chain_hashing": hash_cache_report(),
        "training_boots_per_mode": args.training, "pairs_per_mode": args.pairs, "bootstrap_seed": args.seed,
        "pair_order": "static first on odd pairs, adaptive first on even pairs",
        "evaluation": "disposable snapshots of the same per-mode trained overlay; no training writes",
        "host_cache": "uncontrolled; no host cache eviction",
    })
    print(directory, flush=True)
    return verify_fallback(image, args, directory) if args.verify_fallback else study(image, args, directory)


if __name__ == "__main__":
    sys.exit(main())
