# Aggregate handoff with IPC and log-reader state fuzz r3

## Configuration

- Target: `reexec_handoff`; libFuzzer with AddressSanitizer via `cargo-fuzz`.
- Command: `CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run reexec_handoff -- -max_len=65536 -max_total_time=60`
- Valid seed: `fuzz/corpus/reexec_handoff/minimal-v3`, with a pending start request, log cursor, and unfinished service log line.
- The corpus also includes earlier envelope versions, which current decoding rejects.

## Result

The run completed **4,522,290 inputs in 61 seconds**, reached coverage **1,480** and feature count **2,699**, and reported **no crashes or sanitizer findings**. Peak reported RSS was **434 MiB**.

The v3 envelope adds each service log reader's partial line, severity, dropped-line state, rate-limit token count, and monotonic refill timestamp. It verifies the reader's source token and unit against the descriptor manifest. The raw output is `fuzz.log`; source and corpus hashes are in `source-corpus-sha256.txt`. This campaign validates the codec, not actual descriptor transfer or restoration of a log pipe after `execve`.
