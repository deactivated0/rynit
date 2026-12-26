# Lifecycle snapshot codec fuzz run r2

## Scope

This run exercised the versioned, bounded per-unit lifecycle-record decoder and canonical re-encoder from the current source. It does not test PID 1 re-execution, descriptor transfer, restoration of manager state, or the entire supervisor.

## Configuration and result

- Command: `CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run reexec_lifecycle -- -max_len=65536 -max_total_time=60`
- Toolchain: `rustc 1.102.0-nightly (e25a27c33 2026-12-10)`, `cargo-fuzz 0.13.2`
- Runtime: 61 seconds
- Executions: 9,007,719
- Final libFuzzer coverage counters: 334; feature count: 416
- Peak reported RSS: 130 MiB
- Crashes or sanitizer reports: none
- Corpus at start: 34 inputs, 5,923 bytes

The raw transcript is `fuzz.log`. Current source and corpus hashes are listed in `source-sha256.txt` and `corpus-sha256.txt`. The target can be rerun with the command above.

## Limits

Coverage counters describe this decoder target only. The codec carries a partial unit-state projection, not the complete manager lifecycle snapshot required for a safe image replacement. `rynctl daemon-reexec` remains unavailable, and no claim of safe PID 1 re-execution is made.
