#!/usr/bin/env python3
"""Plot paired startup differences for the storage-admission study."""

import argparse
import json
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("summary", type=Path, nargs="+", help="completed study summaries in display order")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    modes = {}
    for source in args.summary:
        modes.update(json.loads(source.read_text()))
    titles = {"target_ready_ms": "Full target readiness", "cpu_ready_ms": "Independent CPU service readiness"}
    fig, axes = plt.subplots(1, 2, figsize=(9, 2.8), layout="constrained")
    for axis, (metric, title) in zip(axes, titles.items()):
        for index, (name, result) in enumerate(modes.items()):
            paired = result["capped_minus_uncapped"][metric]
            low, high = paired["median_rank_interval_95"]
            mid = paired["median"]
            axis.errorbar(mid, index, xerr=[[mid - low], [high - mid]], fmt="o", capsize=4, color="#2366a3")
        axis.set_yticks(range(len(modes)), [f"{name} ({modes[name]['complete_pairs']} pairs)" for name in modes])
        axis.invert_yaxis()
        axis.axvline(0, color="#65768b", linestyle="--", linewidth=1)
        axis.grid(axis="x", alpha=0.23)
        axis.set(title=title, xlabel="Capped minus uncapped (ms)")
    fig.suptitle("Paired median differences with 95% median rank intervals")
    fig.savefig(args.output, metadata={"Date": None})


if __name__ == "__main__":
    main()
