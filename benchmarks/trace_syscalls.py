#!/usr/bin/env python3
"""Summarize intrusive PID 1 syscall traces from paired compare.py runs."""

import argparse
from collections import defaultdict
import json
from pathlib import Path
import re
import statistics

EVENT = re.compile(r"^\s*\S+-1\s+\[\d+\]\s+\S+\s+(\d+)\.(\d+): sys_(enter|exit): NR (\d+)(?:\s|$)")
READY = re.compile(r"^RYNIT_COMPARE_READY .*?entry_ns=(\d+) ready_ns=(\d+) ")
NAMES = {0: "read", 1: "write", 3: "close", 9: "mmap", 11: "munmap", 16: "ioctl",
         17: "pread64", 21: "access", 39: "getpid", 45: "recvfrom", 53: "socketpair",
         56: "clone", 57: "fork", 59: "execve", 61: "wait4", 83: "mkdir",
         72: "fcntl", 202: "futex", 203: "sched_setaffinity", 204: "sched_getaffinity",
         231: "exit_group", 232: "epoll_wait", 233: "epoll_ctl",
         257: "openat", 262: "newfstatat", 281: "epoll_pwait", 286: "timerfd_settime",
         247: "waitid", 291: "epoll_create1", 332: "statx", 434: "pidfd_open", 435: "clone3", 436: "close_range"}


def analyze(trace, serial):
    if not trace.startswith("RYNIT_TRACE_LOSS=0\n") or "RYNIT_TRACE_COMPLETE" not in trace:
        raise ValueError("trace is incomplete or not loss checked")
    markers = [match for line in serial.splitlines() if (match := READY.match(line.strip()))]
    if len(markers) != 1:
        raise ValueError("expected one readiness interval")
    start, end = map(int, markers[0].groups())
    if not 0 < start < end:
        raise ValueError("invalid readiness interval")
    active = None
    counts = defaultdict(int)
    elapsed_ns = defaultdict(int)
    unmatched = 0
    handshake_calls = 0
    handshake_ns = 0
    handoff_end = None
    for line in trace.splitlines():
        match = EVENT.match(line)
        if not match:
            continue
        seconds, fraction, event, number = match.groups()
        timestamp = int(seconds) * 1_000_000_000 + int((fraction + "000000000")[:9])
        number = int(number)
        if timestamp < start or timestamp > end:
            continue
        if event == "enter":
            if active is not None:
                unmatched += 1
            arguments = re.search(r"sys_enter: NR 45 \(([^)]*)\)", line) if number == 45 else None
            parts = [part.strip() for part in arguments[1].split(",")] if arguments else []
            handshake = len(parts) >= 4 and parts[2:4] == ["8", "0"]
            active = (number, timestamp, handshake)
        elif active is not None and active[0] == number:
            counts[number] += 1
            elapsed_ns[number] += timestamp - active[1]
            if number == 59 and handoff_end is None and re.search(r"=\s+0\s*$", line):
                handoff_end = timestamp
            if active[2] and re.search(r"=\s+0\s*$", line):
                handshake_calls += 1
                handshake_ns += timestamp - active[1]
            active = None
        else:
            unmatched += 1
    if active is not None:
        unmatched += 1
    if not counts:
        raise ValueError("no PID 1 syscalls overlap the readiness interval")
    return {"calls": dict(counts), "elapsed_ns": dict(elapsed_ns), "unmatched_events": unmatched,
            "entry_to_first_exec_return_ns": None if handoff_end is None else handoff_end - start,
            "first_exec_return_to_ready_ns": None if handoff_end is None else end - handoff_end,
            "exec_status_recv_candidates": handshake_calls, "exec_status_recv_candidate_ns": handshake_ns}


def manager_labels(sample):
    if {"candidate", "reference"} <= sample.keys():
        return "candidate", "reference"
    if {"rynit", "dinit"} <= sample.keys():
        return "rynit", "dinit"
    raise ValueError(f"sample {sample.get('pair', '?')} has no supported manager pair")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    options = parser.parse_args()
    samples = json.loads((options.directory / "samples.json").read_text())
    pairs = []
    labels = None
    for sample in samples:
        sample_labels = manager_labels(sample)
        if labels is None:
            labels = sample_labels
        elif labels != sample_labels:
            raise ValueError("trace samples use inconsistent manager pairs")
        if any(sample[label]["error"] for label in sample_labels):
            continue
        pair = {}
        for source_label, result_label in zip(sample_labels, ("candidate", "reference")):
            stem = f"{sample['pair']:03d}-{source_label}"
            pair[result_label] = analyze(
                (options.directory / f"{stem}.trace").read_text(),
                (options.directory / f"{stem}.serial").read_text(errors="replace"),
            )
        pairs.append(pair)
    if not pairs:
        raise SystemExit("no complete trace pairs")
    numbers = sorted({number for pair in pairs for side in pair.values() for number in side["calls"]})
    result = []
    for number in numbers:
        calls = [p["reference"]["calls"].get(number, 0) - p["candidate"]["calls"].get(number, 0) for p in pairs]
        elapsed = [(p["reference"]["elapsed_ns"].get(number, 0) - p["candidate"]["elapsed_ns"].get(number, 0)) / 1e6 for p in pairs]
        result.append({"syscall": NAMES.get(number, f"nr_{number}"), "number": number,
                       "median_call_difference": statistics.median(calls),
                       "median_elapsed_difference_ms": statistics.median(elapsed)})
    result.sort(key=lambda row: abs(row["median_elapsed_difference_ms"]), reverse=True)
    candidates = [p["candidate"]["exec_status_recv_candidate_ns"] / 1e6 for p in pairs]
    references = [p["reference"]["exec_status_recv_candidate_ns"] / 1e6 for p in pairs]
    handoff_intervals = {}
    for metric in ("entry_to_first_exec_return_ns", "first_exec_return_to_ready_ns"):
        matched = [(pair["candidate"][metric], pair["reference"][metric]) for pair in pairs]
        complete = [(old, new) for old, new in matched if old is not None and new is not None]
        if complete:
            handoff_intervals[metric] = {
                "pairs": len(complete),
                "candidate_median_ms": statistics.median(old for old, _ in complete) / 1e6,
                "reference_median_ms": statistics.median(new for _, new in complete) / 1e6,
                "paired_median_reference_minus_candidate_ms": statistics.median(
                    new - old for old, new in complete
                ) / 1e6,
            }
    print(json.dumps({"pairs": len(pairs),
                      "comparison": {"candidate": labels[0], "reference": labels[1],
                                     "difference": "reference minus candidate"},
                      "unmatched_events": sum(side["unmatched_events"] for pair in pairs for side in pair.values()),
                      "handoff_intervals": handoff_intervals,
                      "exec_status_recv_candidates": {
                          "candidate_counts": [p["candidate"]["exec_status_recv_candidates"] for p in pairs],
                          "reference_counts": [p["reference"]["exec_status_recv_candidates"] for p in pairs],
                          "candidate_median_wall_ms": statistics.median(candidates),
                          "reference_median_wall_ms": statistics.median(references),
                          "paired_median_reference_minus_candidate_ms": statistics.median([b-a for a, b in zip(candidates, references)]),
                          "method": "recvfrom length 8, flags 0, return 0; a trace signature consistent with Rust's exec-status handshake, not independently proven"},
                      "note": "Wall time inside syscalls includes scheduling and blocking; tracing perturbs execution. Differences are reference minus candidate.",
                      "syscalls": result}, indent=2))


if __name__ == "__main__":
    main()
