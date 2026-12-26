#!/usr/bin/env python3
"""Plot paired desktop-readiness differences from a desktop scheduler study."""

import argparse
import json
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("study", type=Path, help="completed desktop_schedule.py run directory")
    parser.add_argument("output", type=Path, help="SVG output path")
    args = parser.parse_args()
    samples = json.loads((args.study / "samples.json").read_text())
    summary = json.loads((args.study / "summary.json").read_text())
    pairs = {}
    for sample in samples:
        if sample.get("error"):
            continue
        pairs.setdefault(sample["pair"], {})[sample["policy"]] = sample[
            "authenticated_to_desktop_ready_ms"]
    differences = [pair["adaptive"] - pair["static"] for pair in pairs.values()
                   if pair.keys() >= {"adaptive", "static"}]
    paired = summary["paired_desktop_readiness"]
    if len(differences) != paired["complete_pairs"] or not differences:
        parser.error("sample pairs do not match the complete-pair summary")

    figure, axis = plt.subplots(figsize=(8.6, 4.2), layout="constrained")
    axis.axvline(0, color="#4b5563", linewidth=1, zorder=0)
    for index, difference in enumerate(differences):
        jitter = ((index * 7) % 17 - 8) * 0.025
        axis.scatter(difference, jitter, color="#3b82a0", s=24, alpha=0.62,
                     edgecolors="none", zorder=2)
    median = paired["median_difference_ms"]
    interval = paired["bootstrap_median_interval_95_ms"]
    axis.plot(interval, [0, 0], color="#174a66", linewidth=3, zorder=3)
    axis.scatter(median, 0, color="#174a66", marker="D", edgecolors="white",
                 linewidths=0.8, s=58, zorder=4)
    axis.set_yticks([])
    axis.set_ylim(-0.42, 0.42)
    axis.set_xlabel("Desktop-ready time difference (adaptive − static, ms)")
    axis.set_title(f"Artix desktop readiness: {len(differences)} matched KVM pairs",
                   loc="left")
    axis.text(0.01, 0.96,
              f"Median {median:.1f} ms · 95% bootstrap interval "
              f"[{interval[0]:.1f}, {interval[1]:.1f}] ms",
              transform=axis.transAxes, va="top", color="#334155", fontsize=9)
    axis.spines[["top", "right", "left"]].set_visible(False)
    axis.tick_params(axis="y", length=0)
    axis.grid(axis="x", color="#dce3eb", alpha=0.7)
    axis.set_axisbelow(True)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    figure.savefig(args.output, metadata={"Date": None})


if __name__ == "__main__":
    main()
