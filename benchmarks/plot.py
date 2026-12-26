#!/usr/bin/env python3
"""Plot every successful boot observation from a bench run (requires Matplotlib)."""

import argparse
import json
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("samples", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--target", help="target to select from the boot results")
    parser.add_argument("--desktop", action="store_true", help="plot the headless desktop timing series")
    args = parser.parse_args()
    samples = json.loads(args.samples.read_text())
    target = args.target or ("interactive-lab.target" if args.desktop else "default.target")
    valid = [row for row in samples if not row.get("error") and row.get("target") == target and "console_login_ms" in row]
    if not valid:
        parser.error(f"no successful samples for {target}")
    fig, axes = plt.subplots(1, 2, figsize=(10, 4.8), layout="constrained")
    panels = [
        ("Guest manager time", [("manager_init_ms", "Manager initialization"), ("target_ready_ms", "Target readiness")]),
        ("Host-observed time", [("host_target_signal_ms", "Target marker"), ("console_login_ms", "Serial login prompt")]),
    ]
    figure_title = f"Artix KVM boot to {target}"
    if args.desktop:
        panels = [
            ("Guest manager time", [("target_ready_ms", "Artix session and test account"),
                                    ("desktop_manager_ready_ms", "Labwc and media readiness")]),
            ("Host-observed time", [("authenticated_to_desktop_ready_ms", "Authenticated login to desktop"),
                                    ("desktop_teardown_ms", "Desktop shutdown"),
                                    ("desktop_ready_ms", "QEMU launch to desktop")]),
        ]
        figure_title = "Artix KVM headless labwc session"
    for axis, (panel_title, series) in zip(axes, panels):
        for key, label in series:
            if not all(key in row for row in valid):
                parser.error(f"missing {key} in a successful sample")
            values = sorted(row[key] for row in valid)
            ranks = range(1, len(values) + 1)
            axis.step(values, [rank / len(values) for rank in ranks], where="post", label=label, linewidth=2)
        axis.set_title(panel_title)
        axis.set_xlabel("Elapsed time (ms, log scale)")
        axis.set_xscale("log")
        axis.set_ylabel("Fraction of completed runs")
        axis.set_ylim(0, 1.04)
        axis.grid(axis="y", alpha=0.25)
        axis.legend(loc="upper center", bbox_to_anchor=(0.5, -0.24), frameon=False, fontsize=8)
    fig.suptitle(f"{figure_title} · {len(valid)}/{len(samples)} completed")
    fig.savefig(args.output, metadata={"Date": None})


if __name__ == "__main__":
    main()
