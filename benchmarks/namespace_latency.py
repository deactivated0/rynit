#!/usr/bin/env python3
"""Summarize paired service launch latency from an Artix namespace test trace."""
import argparse
import json
from pathlib import Path
import re

from boot import describe
from compare import describe_paired

RECORD = re.compile(rb"^RYNIT_NAMESPACE_LATENCY pair=(\d+) plain_ns=(\d+) isolated_ns=(\d+)\r*$", re.MULTILINE)


def summarize(console):
    rows = [
        {"pair": int(pair), "plain_ns": int(plain), "isolated_ns": int(isolated)}
        for pair, plain, isolated in RECORD.findall(console)
    ]
    if [row["pair"] for row in rows] != list(range(1, 31)):
        raise ValueError("expected 30 consecutive launch pairs")
    if any(min(row["plain_ns"], row["isolated_ns"]) <= 0 for row in rows):
        raise ValueError("each paired launch must have a positive duration")
    if b"RYNIT_NAMESPACE_TEST_COMPLETE" not in console:
        raise ValueError("the Artix guest did not report a completed namespace test")
    return {
        "metric": "guest monotonic-clock nanoseconds from start request through oneshot readiness",
        "samples": rows,
        "plain": describe([row["plain_ns"] for row in rows]),
        "isolated": describe([row["isolated_ns"] for row in rows]),
        "isolated_minus_plain": describe_paired([row["isolated_ns"] - row["plain_ns"] for row in rows]),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path)
    args = parser.parse_args()
    try:
        print(json.dumps(summarize(args.trace.read_bytes()), indent=2))
    except (OSError, ValueError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
