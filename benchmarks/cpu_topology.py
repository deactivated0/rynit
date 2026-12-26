#!/usr/bin/env python3
"""Compare CPU-bound frame-workload latency on logical and physical-core masks."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import shutil
import statistics
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
PROBE = ROOT / "benchmarks" / "cpu_topology_probe.c"


def parse_cpu_list(value):
    result = set()
    for part in value.strip().split(","):
        if not part:
            raise ValueError("empty CPU list component")
        bounds = part.split("-", 1)
        first = int(bounds[0])
        last = int(bounds[1]) if len(bounds) == 2 else first
        if first < 0 or first > last:
            raise ValueError(f"invalid CPU range {part!r}")
        overlap = result.intersection(range(first, last + 1))
        if overlap:
            raise ValueError(f"duplicate CPU IDs in {part!r}")
        result.update(range(first, last + 1))
    if not result:
        raise ValueError("empty CPU set")
    return result


def cpu_list(cpus):
    values = sorted(cpus)
    ranges = []
    start = end = values[0]
    for cpu in values[1:]:
        if cpu == end + 1:
            end = cpu
            continue
        ranges.append(f"{start}-{end}" if start != end else str(start))
        start = end = cpu
    ranges.append(f"{start}-{end}" if start != end else str(start))
    return ",".join(ranges)


def topology_masks(sysfs, allowed):
    groups = []
    for cpu in sorted(allowed):
        path = sysfs / f"cpu{cpu}/topology/thread_siblings_list"
        siblings = parse_cpu_list(path.read_text())
        if cpu not in siblings:
            raise ValueError(f"CPU {cpu} is missing from its sibling list")
        for group in groups:
            overlap = siblings & group
            if overlap and siblings != group:
                raise ValueError("overlapping thread-sibling groups")
        if siblings not in groups:
            groups.append(siblings)
    physical = {min(group & allowed) for group in groups}
    return groups, physical


def model_name():
    for line in Path("/proc/cpuinfo").read_text().splitlines():
        if line.startswith("model name"):
            return line.split(":", 1)[1].strip()
    return platform.processor()


def run_variant(taskset, binary, mask, frames, workers, iterations):
    command = [
        taskset,
        "--cpu-list",
        mask,
        binary,
        str(frames),
        str(workers),
        str(iterations),
    ]
    started = time.monotonic_ns()
    result = subprocess.run(command, check=True, capture_output=True, text=True)
    duration_ns = time.monotonic_ns() - started
    measurement = json.loads(result.stdout)
    measurement["wall_duration_ns"] = duration_ns
    return measurement


def bootstrap_median_interval(differences, seed, samples=10000):
    randomizer = random.Random(seed)
    medians = []
    for _ in range(samples):
        selected = [randomizer.choice(differences) for _ in differences]
        medians.append(statistics.median(selected))
    medians.sort()
    return [medians[int(0.025 * (samples - 1))], medians[int(0.975 * (samples - 1))]]


def summarize(pairs, metric, seed):
    differences = [
        pair["physical_cores"][metric] - pair["all_logical"][metric]
        for pair in pairs
    ]
    positive = sum(value > 0 for value in differences)
    negative = sum(value < 0 for value in differences)
    return {
        "metric": metric,
        "physical_minus_all_logical_median_ns": statistics.median(differences),
        "paired_mean_difference_ns": statistics.mean(differences),
        "paired_median_95_percent_bootstrap_interval_ns": bootstrap_median_interval(
            differences, seed
        ),
        "physical_lower_pairs": negative,
        "ties": len(differences) - positive - negative,
        "physical_higher_pairs": positive,
        "all_logical_median_ns": statistics.median(
            pair["all_logical"][metric] for pair in pairs
        ),
        "physical_core_median_ns": statistics.median(
            pair["physical_cores"][metric] for pair in pairs
        ),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pairs", type=int, default=30)
    parser.add_argument("--frames", type=int, default=400)
    parser.add_argument("--workers", type=int, default=6)
    parser.add_argument("--iterations", type=int, default=750_000)
    parser.add_argument("--seed", type=int, default=20261212)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if not 1 <= args.pairs <= 200 or not 1 <= args.frames <= 100_000:
        parser.error("pairs or frames are outside supported bounds")
    taskset = shutil.which("taskset")
    gcc = shutil.which("gcc")
    if not taskset or not gcc:
        parser.error("taskset and gcc are required; the script installs nothing")
    allowed = os.sched_getaffinity(0)
    if not allowed:
        parser.error("the current process has no allowed CPUs")
    sysfs = Path("/sys/devices/system/cpu")
    groups, physical = topology_masks(sysfs, allowed)
    if physical == allowed:
        parser.error("physical-core and all-logical masks are identical; no comparison possible")
    if args.workers >= len(allowed):
        parser.error("worker count must be less than the allowed logical CPU count")
    output = args.output.resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    order = random.Random(args.seed)
    pairs = []
    with tempfile.TemporaryDirectory(prefix="rynit-cpu-topology-") as temporary:
        binary = Path(temporary) / "cpu_topology_probe"
        build = subprocess.run(
            [
                gcc,
                "-O2",
                "-std=c11",
                "-pthread",
                "-Wall",
                "-Wextra",
                "-Werror",
                str(PROBE),
                "-o",
                str(binary),
            ],
            check=True,
            capture_output=True,
            text=True,
        )
        binary_hash = hashlib.sha256(binary.read_bytes()).hexdigest()
        for pair_index in range(args.pairs):
            variants = ["all_logical", "physical_cores"]
            order.shuffle(variants)
            pair = {"pair": pair_index + 1, "order": variants}
            for variant in variants:
                mask = allowed if variant == "all_logical" else physical
                pair[variant] = run_variant(
                    taskset,
                    str(binary),
                    cpu_list(mask),
                    args.frames,
                    args.workers,
                    args.iterations,
                )
            pairs.append(pair)
            print(
                f"pair={pair_index + 1}/{args.pairs} "
                f"all_logical_p99_ns={pair['all_logical']['p99_ns']} "
                f"physical_core_p99_ns={pair['physical_cores']['p99_ns']}",
                flush=True,
            )
    report = {
        "schema": "rynit-cpu-topology-benchmark-v1",
        "scope": "synthetic CPU-bound frame work with busy worker threads; not a game or GPU benchmark",
        "host": {
            "cpu": model_name(),
            "kernel": platform.release(),
            "logical_cpu_count": os.cpu_count() or 0,
            "process_allowed_cpus": cpu_list(allowed),
            "physical_core_policy_cpus": cpu_list(physical),
            "thread_sibling_groups": [cpu_list(group) for group in groups],
            "affinity_method": "taskset per benchmark process; no persistent host settings changed",
        },
        "workload": {
            "paired_runs": args.pairs,
            "frames_per_run": args.frames,
            "busy_worker_threads": args.workers,
            "integer_iterations_per_frame": args.iterations,
            "order_seed": args.seed,
        },
        "toolchain": {
            "compiler": subprocess.run(
                [gcc, "--version"], check=True, capture_output=True, text=True
            ).stdout.splitlines()[0],
            "flags": ["-O2", "-std=c11", "-pthread", "-Wall", "-Wextra", "-Werror"],
            "binary_sha256": binary_hash,
            "build_stderr": build.stderr,
        },
        "summaries": [
            summarize(pairs, metric, args.seed + index)
            for index, metric in enumerate(["mean_ns", "p50_ns", "p95_ns", "p99_ns", "max_ns"])
        ],
        "pairs": pairs,
        "limitations": [
            "The workload is synthetic integer computation with CPU contention, not a game engine.",
            "It has no rendering, GPU, input, audio, or desktop workload and cannot establish FPS or gaming benefit.",
            "Host activity and CPU frequency were not controlled; results describe this run only.",
        ],
    }
    output.write_text(json.dumps(report, indent=2) + "\n")
    print(f"wrote {output}")


if __name__ == "__main__":
    main()
