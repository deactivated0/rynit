# Lifecycle snapshot codec fuzz run r1

## Scope

This run exercised the versioned, bounded per-unit lifecycle-record decoder and canonical re-encoder. It does not test PID 1 re-execution, descriptor transfer, restoration of manager state, or the entire supervisor.

## Configuration and result

- Command: `CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run reexec_lifecycle -- -max_len=65536 -max_total_time=60`
- Toolchain: `rustc 1.102.0-nightly (e25a27c33 2026-12-10)`, `cargo-fuzz 0.13.2`
- Runtime: 61 seconds
- Executions: 9,611,951
- Final libFuzzer coverage counters: 334; feature count: 417
- Peak reported RSS: 247 MiB
- Crashes or sanitizer reports: none
- Corpus at start: 30 inputs, 5,108 bytes, including a valid minimal snapshot
- Corpus at end: 31 inputs, 5,308 bytes

The raw libFuzzer transcript is retained as `fuzz.log`; input and source SHA-256 values are in `source-sha256.txt`. The target can be rerun using the command above.

## Limits

Coverage counters describe this decoder target only. The codec contains a partial unit-state projection, not the complete manager lifecycle snapshot required for a safe image replacement. `rynctl daemon-reexec` remains unavailable, and no claim of safe PID 1 re-execution is made.
