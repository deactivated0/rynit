# Scheduler snapshot codec fuzz run r1

## Scope

This run exercised decoding and canonical re-encoding of the bounded scheduler snapshot section: ready queues, unit deadlines, boot samples, learned priorities, and scheduler counters. It does not test restoration, descriptor transfer, or PID 1 re-execution.

## Configuration and result

- Command: `CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run reexec_scheduler -- -max_len=65536 -max_total_time=60`
- Toolchain: `rustc 1.102.0-nightly (e25a27c33 2026-12-10)`, `cargo-fuzz 0.13.2`
- Runtime: 61 seconds
- Executions: 7,740,872
- Final libFuzzer coverage counters: 500; feature count: 971
- Peak reported RSS: 452 MiB
- Crashes or sanitizer reports: none
- Starting corpus: one valid 288-byte scheduler snapshot

The raw transcript is `fuzz.log`. Current source and corpus hashes are listed in `source-sha256.txt` and `corpus-sha256.txt`.

## Limits

Coverage counters describe this decoder target only. Scheduler state is one section of the future manager handoff. Pending IPC clients, activation objects, mount workers, process/log internals, and a live exec/restore path remain outside this snapshot.
