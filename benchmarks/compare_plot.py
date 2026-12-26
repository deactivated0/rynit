#!/usr/bin/env python3
"""Plot paired observations from a matched guest comparison."""

import argparse
import json
from pathlib import Path
from statistics import median

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("samples", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    samples = json.loads(args.samples.read_text())
    builds = bool(samples and "candidate" in samples[0])
    graph_cache = bool(samples and "compiled" in samples[0])
    launch = bool(samples and "sync" in samples[0])
    names = {"dinit": "Dinit", "s6": "s6", "openrc": "OpenRC", "runit": "runit", "systemd": "systemd"}
    rival = next((name for name in names if samples and name in samples[0]), "dinit")
    keys = ("candidate", "reference") if builds else ("rynit", rival)
    labels = ("Candidate", "Reference") if builds else ("Rynit", names[rival])
    if graph_cache:
        keys, labels = ("compiled", "text"), ("Compiled", "Text")
    if launch:
        keys, labels = ("sync", "async"), ("Synchronous", "Asynchronous")
    pairs = [pair for pair in samples if all(not pair[key]["error"] for key in keys)]
    if not pairs:
        parser.error("no complete pairs")
    figures = [
        ("manager_to_ready_ms", "Manager entry to service readiness", "Milliseconds"),
        ("login_ready_ms", "QEMU launch to login prompt", "Milliseconds"),
        ("pid1_pss_kib", "PID 1 proportional memory", "KiB"),
    ]
    if (builds or graph_cache or launch) and all("pid1_read_calls" in pair[key] for pair in pairs for key in keys):
        figures[1] = ("pid1_read_calls", "PID 1 read calls at readiness", "Calls")
    if not (builds or graph_cache or launch) and all("supervisor_pss_kib" in pair[key] for pair in pairs for key in keys):
        figures.append(("supervisor_pss_kib", "Supervisor proportional memory", "KiB"))
    if all("poweroff_ms" in pair[key] for pair in pairs for key in keys):
        figures.append(("poweroff_ms", "Native poweroff", "Milliseconds"))
    fig, axes = plt.subplots(1, len(figures), figsize=(3.5 * len(figures), 4.4), layout="constrained")
    for axis, (field, title, units) in zip(axes, figures):
        left, right = ([pair[key][field] for pair in pairs] for key in keys)
        for first, second in zip(left, right):
            axis.plot((0, 1), (first, second), color="#93a2ab", alpha=0.32, linewidth=0.9)
        axis.scatter([0] * len(pairs), left, color="#2366a3", alpha=0.65, s=13, zorder=3)
        axis.scatter([1] * len(pairs), right, color="#b05623", alpha=0.65, s=13, zorder=3)
        for x, values, color in ((0, left, "#2366a3"), (1, right, "#b05623")):
            mid = median(values)
            axis.hlines(mid, x - 0.09, x + 0.09, color=color, linewidth=3, zorder=4)
        axis.set_xticks((0, 1), labels)
        axis.set_xlim(-0.28, 1.28)
        axis.grid(axis="y", alpha=0.24)
        axis.set_title(title)
        axis.set_ylabel(units)
        if field == "poweroff_ms":
            axis.set_yscale("log")
    title = "Paired Rynit builds" if builds else "Matched Linux KVM workload"
    if graph_cache:
        title = "Rynit unit graph load paths"
    if launch:
        title = "Rynit service launch modes"
    fig.suptitle(f"{title} · {len(pairs)}/{len(samples)} complete pairs")
    fig.savefig(args.output, metadata={"Date": None})


if __name__ == "__main__":
    main()
