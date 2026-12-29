# Current-source parser fuzz campaigns r126

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Completed 2026-12-12 using Rust nightly `1.102.0-nightly (e25a27c33 2026-12-10)` and cargo-fuzz `0.13.2`. These were unprivileged host-side campaigns because QEMU is not installed in this environment. Fuzzer binaries were built with AddressSanitizer and libFuzzer coverage instrumentation; `__asan_init` and sanitizer coverage symbols were present in the resulting binaries. No crash artifacts or sanitizer diagnostics were reported.

The commands used the current `fuzz/` targets and placed Cargo build products under `/tmp/rynit-fuzz-target`:

```sh
CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run unit -- -max_len=16384 -max_total_time=60 -print_final_stats=1
CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run ipc_request -- -max_len=2048 -max_total_time=60 -print_final_stats=1
CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run log_stream -- -max_len=8192 -max_total_time=60 -print_final_stats=1
CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run reexec_manifest -- -max_len=16384 -max_total_time=60 -print_final_stats=1
```

| Target | Seed files | Executions | Runtime | Exec/s | Coverage | Features | New corpus inputs | Peak RSS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| unit | 9,736 | 9,737 | 88 s | 110 | 4,041 | 14,071 | 0 | 285 MiB |
| ipc_request | 234 | 13,710,665 | 61 s | 224,765 | 92 | 309 | 0 | 504 MiB |
| log_stream | 1,281 | 4,289,627 | 61 s | 70,321 | 456 | 1,645 | 42 | 505 MiB |
| reexec_manifest | 89 | 10,940,684 | 61 s | 179,355 | 271 | 531 | 10 | 528 MiB |

The unit target's measured wall time includes loading its large corpus and exceeded `-max_total_time=60`; the libFuzzer log records the actual 88 seconds. The other three runs completed in 61 seconds each. The two new corpora were retained under `fuzz/corpus/log_stream/` and `fuzz/corpus/reexec_manifest/`.

The source snapshot used by the campaigns is identified by these SHA-256 hashes:

```text
b24a88f66a7ab9d919e3c6d7d4856aa295efa8329fae56dd9bdbf040fd393217  crates/rynit/src/config.rs
fe27fd20dd57ea25cf14e89a203d2a4f45bcb3381c2b929f7d8c5d50dbfa9ffd  crates/rynit/src/ipc.rs
ddbaf5ade175f3ea3af10f68c9c39ef1d296890b8ac10b0dbcb841769c01df72  crates/rynit/src/log_protocol.rs
d012cb57d9362e8b6b2edfa28b7bff3a601efd2dd707a2d9e71c81c2132c5365  crates/rynit/src/reexec.rs
```

Full stdout and stderr are retained in the four `.log` files. These parser/codec campaigns do not exercise PID 1 lifecycle behavior, prove that `daemon-reexec` is safe, or replace QEMU service-supervision and resource-pressure testing.
