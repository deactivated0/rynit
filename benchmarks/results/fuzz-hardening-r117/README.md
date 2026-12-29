# Extended parser, IPC, and log-stream fuzzing

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Three libFuzzer campaigns ran for 180 seconds each against a temporary copy of the current locked workspace, using Rust nightly and cargo-fuzz 0.13.2. The campaign was unprivileged on the x86-64 development host running kernel `7.3.4-1-cachyos`; no privileged operations or host configuration changes were made. Source, build output, and generated corpora stayed in `/tmp` while the campaigns ran. The logs, minimized coverage corpora, and added seeds are retained below.

| Target | Seed corpus | Executions | Final coverage / features | Peak RSS | Outcome |
|---|---:|---:|---:|---:|---|
| Unit parser and graph compiler | 1,478 files | 3,845,483 | 2,617 / 10,070 | 505 MiB | No crash or timeout |
| IPC request decoder | 215 files | 44,462,979 | 92 / 308 | 514 MiB | No crash or timeout |
| Log stream decoder | 627 files | 16,604,849 | 456 / 1,638 | 527 MiB | No crash or timeout |

The measured coverage is specific to these instrumented binaries and corpora. In particular, the IPC decoder has fewer instrumented branches; this run adds duration and input volume, not broad coverage. LibFuzzer minimized each accumulated corpus. Content not already present in the project corpus was added as regression seeds: 1,502 unit inputs, 8 IPC inputs, and 261 log-stream inputs (about 0.64 MiB of payload; filesystem allocation is larger due to the number of small files). The corpus additions were replayed by the successful merge/minimization passes.

The campaigns used the default AddressSanitizer configuration. No crash, timeout, sanitizer report, or saved crash artifact was produced. The complete run and corpus-minimization logs are unit, unit cmin, IPC, IPC cmin, log stream, and log-stream cmin. This does not replace longer release fuzzing, kernel/VM fault injection, or long-running memory and descriptor endurance tests.

Reproduction from a temporary source copy containing `Cargo.toml`, `Cargo.lock`, `LICENSE`, `crates/`, and `fuzz/` (omit any pre-existing `fuzz/target/`). Run the commands from that copy's `fuzz/` directory:

```sh
rustc +nightly --version  # 1.102.0-nightly (e25a27c33 2026-12-10)
cargo +nightly fuzz --version  # 0.13.2
CARGO_TARGET_DIR=/tmp/rynit-fuzz-r117-target cargo +nightly fuzz run unit -- \
  -max_total_time=180 -max_len=16384 -timeout=10 -rss_limit_mb=4096
CARGO_TARGET_DIR=/tmp/rynit-fuzz-r117-target cargo +nightly fuzz run ipc_request -- \
  -max_total_time=180 -max_len=2048 -timeout=5 -rss_limit_mb=2048
CARGO_TARGET_DIR=/tmp/rynit-fuzz-r117-target cargo +nightly fuzz run log_stream -- \
  -max_total_time=180 -max_len=8192 -timeout=5 -rss_limit_mb=2048
CARGO_TARGET_DIR=/tmp/rynit-fuzz-r117-target cargo +nightly fuzz cmin -O unit
CARGO_TARGET_DIR=/tmp/rynit-fuzz-r117-target cargo +nightly fuzz cmin -O ipc_request
CARGO_TARGET_DIR=/tmp/rynit-fuzz-r117-target cargo +nightly fuzz cmin -O log_stream
```
