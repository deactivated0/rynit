# Aggregate handoff with IPC state fuzz r2

## Configuration

- Target: `reexec_handoff`; libFuzzer with AddressSanitizer via `cargo-fuzz`.
- Command: `CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run reexec_handoff -- -max_len=65536 -max_total_time=60`
- Valid seed: `fuzz/corpus/reexec_handoff/minimal-v2` (bounded full envelope with a pending start request and a log cursor).
- Additional corpus: prior envelope mutations retained, including legacy-format inputs that must be rejected.

## Result

The run completed **5,536,692 inputs in 61 seconds**, reached coverage **1,217** and feature count **2,216**, and reported **no crashes or sanitizer findings**. Peak reported RSS was **462 MiB**.

The envelope now includes bounded control-client and log-waiter records and cross-checks their tokens against descriptor ownership. The raw output is in `fuzz.log`; exact source and corpus hashes are in `source-corpus-sha256.txt`. Reproduce from the repository root with the command above. This validates the wire codec, not runtime restoration or descriptor transfer.
