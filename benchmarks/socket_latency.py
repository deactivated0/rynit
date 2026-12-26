#!/usr/bin/env python3
"""Summarize native and sd_listen_fds service readiness from the Artix guest trace."""

import argparse
import json
import re
from pathlib import Path

from boot import describe
from compare import describe_paired

RECORD = re.compile(rb"^RYNIT_SDLISTEN_LATENCY pair=(\d+) native_ns=(\d+) compat_ns=(\d+)\r*$", re.MULTILINE)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path)
    args = parser.parse_args()
    try:
        console = args.trace.read_bytes()
    except OSError as error:
        parser.error(str(error))
    rows = [tuple(map(int, record)) for record in RECORD.findall(console)]
    if [pair for pair, _, _ in rows] != list(range(1, 31)) or any(min(a, b) <= 0 for _, a, b in rows):
        parser.error("expected 30 consecutive launch pairs with positive durations")
    if b"RYNIT_SDLISTEN_TEST_COMPLETE" not in console.splitlines():
        parser.error("the Artix guest did not report a completed socket adapter test")
    print(json.dumps({
        "metric": "guest monotonic-clock nanoseconds from blocking start request through service readiness",
        "samples": [{"pair": pair, "native_ns": native, "compat_ns": compat} for pair, native, compat in rows],
        "native": describe([native for _, native, _ in rows]),
        "compat": describe([compat for _, _, compat in rows]),
        "compat_minus_native": describe_paired([compat - native for _, native, compat in rows]),
    }, indent=2))


if __name__ == "__main__":
    main()
