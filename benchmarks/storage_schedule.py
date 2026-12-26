#!/usr/bin/env python3
"""Compare capped and uncapped storage startup on the same Rynit guest."""

import argparse
from pathlib import Path
import re
import time

from boot import describe, lab, sha256
from compare import describe_paired, disk_chain
from schedule import boot, save

TARGET = "storage-lab.target"
DISKS = ("storage-a.service", "storage-b.service", "storage-c.service")
CPU = "storage-cpu.service"
WORK = {*DISKS, CPU, "storage-work.target", "storage-report.service", "schedule-pressure.service",
        "local-fs.service", "hostname.service", "loopback.service"}


def capture(options, pressure, cap, log):
    result = boot(options.image, options.image, options, pressure, "static", log,
                  target=TARGET, work=WORK, storage_jobs=cap)
    if not result["error"]:
        try:
            text = log.read_text(errors="replace")
            if not re.search(rf"^RYNIT_READY target=storage-lab\.target .* jobs={options.jobs} "
                             rf"storage_jobs={cap or 0}\b", text, re.MULTILINE):
                raise ValueError("guest used an unexpected startup limit")
            if result.get("shutdown_forced") is not False or result.get("shutdown_root_read_only") is not True:
                raise ValueError("guest did not shut down cleanly")
            units = {unit["unit"]: unit for unit in result["units"]}
            disk_times = sorted((units[name]["start_ms"], units[name]["ready_ms"]) for name in DISKS)
            if cap == 1 and any(next_start < stop for (_, stop), (next_start, _) in zip(disk_times, disk_times[1:])):
                raise ValueError("capped disk jobs overlapped")
            result["cpu_ready_ms"] = units[CPU]["ready_ms"]
            result["disk_times_ms"] = disk_times
        except (KeyError, TypeError, ValueError) as error:
            result["error"] = str(error)
    save(log.with_suffix(".json"), result)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", type=Path, required=True)
    parser.add_argument("--pairs", type=int, default=30)
    parser.add_argument("--cpus", type=int, default=4)
    parser.add_argument("--memory", type=int, default=4096)
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--timeout", type=int, default=25)
    parser.add_argument("--pressure", choices=("idle", "storage"), nargs="+", default=("idle", "storage"))
    options = parser.parse_args()
    if not 2 <= options.jobs <= 64 or min(options.cpus, options.pairs, options.timeout) < 1 or options.memory < 1024:
        parser.error("require at least two startup jobs and valid VM and run limits")
    if len(set(options.pressure)) != len(options.pressure):
        parser.error("pressure profiles must be unique")
    options.image = options.image.resolve()
    if not options.image.is_file() or not lab.is_state_child(options.image):
        parser.error("use a prepared guest in vm/state")
    root = lab.ROOT / "benchmarks" / "runs" / f"storage-admission-{time.time_ns()}"
    root.mkdir(parents=True)
    kernel, initramfs = lab.ensure_boot_files(options.image)
    save(root / "configuration.json", {
        "target": TARGET, "guest_vcpus": options.cpus, "guest_memory_mib": options.memory,
        "jobs": options.jobs, "pairs": options.pairs, "pressure": list(options.pressure),
        "order": "alternate first variant", "host_cache": "uncontrolled",
        "kernel_sha256": sha256(kernel), "initramfs_sha256": sha256(initramfs),
        "disk_chain": disk_chain(options.image),
    })
    print(root, flush=True)
    summary = {}
    for pressure in options.pressure:
        directory = root / pressure
        directory.mkdir()
        pairs = []
        for number in range(1, options.pairs + 1):
            order = ("uncapped", "capped") if number % 2 else ("capped", "uncapped")
            row = {"pair": number, "order": order}
            for name in order:
                row[name] = capture(options, pressure, 1 if name == "capped" else None,
                                    directory / f"{number:03d}-{name}.serial")
                print(f"{pressure} {number}/{options.pairs} {name}: "
                      f"{row[name]['error'] or row[name]['target_ready_ms']}", flush=True)
            pairs.append(row)
            save(directory / "samples.json", pairs)
        complete = [row for row in pairs if not row["capped"]["error"] and not row["uncapped"]["error"]]
        metrics = ("target_ready_ms", "cpu_ready_ms")
        summary[pressure] = {
            "attempted_pairs": len(pairs), "complete_pairs": len(complete),
            **{mode: {metric: describe([pair[mode][metric] for pair in complete]) for metric in metrics}
               for mode in ("uncapped", "capped")},
            "capped_minus_uncapped": {
                metric: describe_paired([pair["capped"][metric] - pair["uncapped"][metric] for pair in complete])
                for metric in metrics
            },
        }
        save(root / "summary.json", summary)
    return int(any(item["attempted_pairs"] != item["complete_pairs"] for item in summary.values()))


if __name__ == "__main__":
    raise SystemExit(main())
