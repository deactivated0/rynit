# Current-source fuzz campaigns — 2026-12-29

These unprivileged host-side campaigns used source commit `7890f15`. The fuzz binaries were built with Rust nightly `1.102.0-nightly (e25a27c33 2026-12-10)`, `cargo-fuzz 0.13.2`, AddressSanitizer, and libFuzzer coverage instrumentation. Each target ran with a 60-second time limit, a 10-second per-input timeout, and seed `20261229`.

| Target | Inputs executed | Average inputs/second | New corpus units | Peak RSS |
|---|---:|---:|---:|---:|
| `unit` | 1,163,530 | 19,074 | 2,128 | 506 MiB |
| `ipc_request` | 14,308,482 | 234,565 | 99 | 512 MiB |
| `log_stream` | 1,062,999 | 17,426 | 1,092 | 344 MiB |
| `reexec_manifest` | 12,459,035 | 204,246 | 10 | 490 MiB |

All four commands exited successfully. No sanitizer diagnostics or crash artifacts were produced. The disposable corpus copies and raw logs remain in the Games2 VM state area; they are not part of this repository.

These bounded runs add evidence that the exercised parsers handle many malformed inputs without a detected memory error. They do not prove parser correctness, cover the full PID 1 process lifecycle, or replace VM fault-injection and supervision stress tests. No VM boot timing, GPU test, or game test was run.
