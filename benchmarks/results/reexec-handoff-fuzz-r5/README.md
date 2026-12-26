# Aggregate handoff log-ring fuzz campaign r5

## Configuration

- Target: `reexec_handoff`; nightly Rust, cargo-fuzz 0.13.2, libFuzzer with the default AddressSanitizer instrumentation.
- Command: `CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run reexec_handoff -- -max_len=65536 -max_total_time=60`
- Starting corpus: 792 files, including a 909-byte, known-valid v4 seed with pending requests and an empty bounded log ring. The checked-in seed is explicitly decoded by a Rust unit test.

## Result

The campaign completed **3,712,401 inputs in 61 seconds**, with final coverage **1,648**, feature count **3,138**, and peak reported RSS **473 MiB**. It reported **no crashes or sanitizer findings**. The fuzzer retained additional corpus entries; `source-corpus-sha256.txt` records the source files, seed, and post-run corpus state, and `fuzz.log` contains the raw campaign output.

This tests bounded snapshot decoding and encode/decode round trips. It does not test `execve`, live descriptor transfer, or restoration of the manager.
