# Aggregate handoff source-ownership fuzz r4

## Configuration

- Target: `reexec_handoff`; libFuzzer with AddressSanitizer via `cargo-fuzz`.
- Command: `CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run reexec_handoff -- -max_len=65536 -max_total_time=60`
- Seed corpus includes the valid v3 envelope with pending IPC and a partial service log line, plus minimized malformed inputs from earlier campaigns.

## Result

The run completed **3,819,118 inputs in 61 seconds**, reached coverage **1,518** and feature count **2,923**, and reported **no crashes or sanitizer findings**. Peak reported RSS was **436 MiB**.

This run includes source-token ownership validation: tokens cannot be reused across unrelated descriptor owners, and an automount control descriptor requires its event/watch descriptor. The raw log is in `fuzz.log`; `source-corpus-sha256.txt` records the source and corpus used. The result covers bounded codecs, not manager restoration or live FD transfer.
