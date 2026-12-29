# Parser fuzzing r1

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Coverage-guided libFuzzer sessions ran against the IPC packet decoder, log stream parsers, and unit parser/graph compiler. The IPC decoder was split into a pure bounded parser used by both PID 1's socket receive path and the fuzz target.

| Target | Time | Executions | Final counters | Result |
| --- | ---: | ---: | ---: | --- |
| `ipc_request` | 31 s | 7,454,940 | 92 | No crash or sanitizer finding |
| `log_stream` | 61 s | 5,246,015 | 452 | No crash or sanitizer finding |
| `unit` | 61 s | 1,712,577 | 2,029 | No crash or sanitizer finding |

The IPC run used valid and malformed versioned packet seeds. The log run used cursor, entry and batch seeds. The unit run used the checked-in service and graph corpus. Final counter values are libFuzzer coverage counters, not source-line coverage percentages. The initial IPC smoke run started from an empty corpus and is excluded from this table.

Toolchain: `cargo-fuzz 0.13.2`, Rust `1.102.0-nightly (e25a27c33 2026-12-10)`, libfuzzer-sys `0.4.13`. The sessions ran as the unprivileged developer account; they required no root privileges and did not touch host boot configuration. Generated corpus entries and artifacts are ignored; the small hand-written seeds remain checked in.

Reproduce from the repository root:

```sh
cargo +nightly fuzz run ipc_request -- -max_len=2048 -max_total_time=60
cargo +nightly fuzz run log_stream -- -max_len=8192 -max_total_time=60
cargo +nightly fuzz run unit -- -max_len=16384 -max_total_time=60
```

These bounded sessions are an initial malformed-input check, not a substitute for longer release fuzzing or kernel/VM process-supervision stress tests.
