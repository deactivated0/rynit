#!/usr/bin/env python3
"""Plot paired differences from a completed scheduling study."""

import argparse
import json
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402


LABELS = {
    "idle": "Idle",
    "cpu": "CPU contention",
    "memory": "Memory pressure",
    "storage": "Storage contention",
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("study", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    report = json.loads((args.study / "summary.json").read_text())
    concurrency = "profiles" in report
    summary = report["profiles"] if concurrency else report
    topology = bool(summary) and all("cores_minus_logical" in data for data in summary.values())
    if not summary or any(
        not (data["complete_pairs"] if topology else data["paired"]["complete_pairs"])
        for data in summary.values()
    ):
        parser.error("study needs at least one complete pair per reported pressure condition")
    fig, axis = plt.subplots(figsize=(8.3, 3.8), layout="constrained")
    axis.axvline(0, color="#4b5563", linewidth=1, zorder=0)
    labels = []
    for index, (mode, data) in enumerate(summary.items()):
        samples = json.loads((args.study / mode / "samples.json").read_text())
        if topology:
            paired = data["cores_minus_logical"]["target_ready_ms"]
            median = paired["median"]
            interval = paired["median_rank_interval_95"]
            count = data["complete_pairs"]
            points = [(row["pair"], row["cores"]["target_ready_ms"] - row["logical"]["target_ready_ms"])
                      for row in samples if not row["cores"]["error"] and not row["logical"]["error"]]
        else:
            paired = data["paired"]
            median = paired["median_difference_ms"]
            interval = paired["bootstrap_median_interval_95_ms"]
            count = paired["complete_pairs"]
            pairs = {}
            policy_key = "concurrency" if concurrency else "requested"
            for row in samples:
                if not row["error"]:
                    pairs.setdefault(row["pair"], {})[row[policy_key]] = row["target_ready_ms"]
            points = [(pair_id, times["adaptive"] - times["static"])
                      for pair_id, times in pairs.items() if times.keys() >= {"static", "adaptive"}]
        for pair_id, difference in points:
            jitter = ((pair_id * 7) % 19 - 9) * 0.022
            axis.scatter(difference, index + jitter, color="#3b82a0", s=13, alpha=0.45, edgecolors="none")
        if interval is not None:
            axis.plot(interval, [index, index], color="#174a66", linewidth=2.0, zorder=3)
        axis.scatter(median, index, color="#174a66", marker="D", edgecolors="white", linewidths=0.7, s=42, zorder=4)
        labels.append(f"{LABELS[mode]} ({count} pairs)")
    axis.set_yticks(range(len(summary)), labels)
    axis.invert_yaxis()
    title = ("Rynit startup admission on pinned SMT cores" if topology else
             "Rynit PSI-aware startup concurrency" if concurrency else
             "Rynit KVM boot scheduling study")
    axis.set_title(title, loc="left")
    axis.set_xlabel("Target readiness difference (cores − logical, ms)" if topology else
                    "Target readiness difference (adaptive − static, ms)")
    axis.set_ylim(len(summary) - 0.55, -0.45)
    axis.spines[["top", "right", "left"]].set_visible(False)
    axis.tick_params(axis="y", length=0)
    axis.grid(axis="x", color="#dce3eb", alpha=0.65)
    axis.set_axisbelow(True)
    fig.savefig(args.output, metadata={"Date": None})


if __name__ == "__main__":
    main()
