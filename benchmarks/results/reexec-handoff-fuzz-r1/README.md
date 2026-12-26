# Aggregate re-execution handoff codec fuzz r1

## Configuration

- Target: `reexec_handoff`, libFuzzer with AddressSanitizer as provided by `cargo-fuzz`.
- Command: `CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run reexec_handoff -- -max_len=65536 -max_total_time=60`
- Seed corpus: `fuzz/corpus/reexec_handoff/` (valid 518-byte complete snapshot plus minimized mutations retained by libFuzzer).
- Toolchain: Rust nightly / cargo-fuzz; see `fuzz.log` for exact compiler and runner output.

## Result

The retained run completed **7,123,572 inputs in 61 seconds**, reached coverage **886** and feature count **1,578**, and reported **no crash or sanitizer failure**. Peak reported RSS was **470 MiB**. The valid seed exercises decode, graph/target/unit and event-token cross-validation, and canonical re-encoding; arbitrary mutations exercise malformed-envelope rejection.

Reproduce with the command above from the repository root. `fuzz.log` is the raw output. `source-sha256.txt` and `corpus-sha256.txt` record the exact implementation and retained corpus. This validates the aggregate codec only; it does not establish complete runtime state capture, descriptor transfer, or PID 1 restoration.
