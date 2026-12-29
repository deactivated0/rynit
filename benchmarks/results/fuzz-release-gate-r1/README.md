# Extended sanitizer fuzz gate r1

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Date: 2026-12-18  
Result: all four campaigns completed successfully; no crash artifacts or sanitizer findings.

## Scope and results

Four sequential, unprivileged libFuzzer campaigns exercised the service-unit parser/graph compiler, IPC request decoder, persistent-log stream decoder, and PID 1 re-execution manifest decoder. Each ran for the configured 1,800 seconds (the runner reports 1,801 seconds including startup/finalization). The runs totaled **7,204 seconds and 710,575,290 inputs**.

| Target | Runtime (s) | Inputs | Average inputs/s | Coverage edges | Features | Peak RSS | Artifacts |
|---|---:|---:|---:|---:|---:|---:|---:|
| `unit` | 1,801 | 17,819,497 | 9,894 | 4,438 | 18,845 | 573 MiB | 0 |
| `ipc_request` | 1,801 | 394,543,332 | 219,069 | 92 | 310 | 524 MiB | 0 |
| `log_stream` | 1,801 | 29,099,559 | 16,157 | 661 | 2,166 | 504 MiB | 0 |
| `reexec_manifest` | 1,801 | 269,112,902 | 149,424 | 89 | 92 | 511 MiB | 0 |

All four processes exited 0. Logs were checked for AddressSanitizer errors/summaries, UBSan runtime errors, libFuzzer errors, and deadly-signal reports; none were present. Each target confirmed AddressSanitizer and libFuzzer coverage instrumentation. There were no crash artifact files.

The maintained fuzz corpora grew from 14,135 to 23,555 files. The retained `corpus-delta.json` records 9,420 additions and no removed or modified seeds. Corpus contents are covered by before/after SHA-256 manifests. `source-tree-sha256.txt` records the exact source and Cargo manifests used for this campaign.

## Reproduction

Run from the repository root; the current checked-in/retained fuzz corpus is used. All caches and build outputs must remain on `$RYNIT_STORAGE`:

```sh
export CARGO_HOME=$RYNIT_WORKSPACE/cargo-home
export CARGO_TARGET_DIR=$RYNIT_WORKSPACE/cargo-target/fuzz-release-gate-r1
cd $RYNIT_WORKSPACE/fuzz
cargo +nightly fuzz run unit -- -max_len=16384 -max_total_time=1800 -print_final_stats=1
cargo +nightly fuzz run ipc_request -- -max_len=2048 -max_total_time=1800 -print_final_stats=1
cargo +nightly fuzz run log_stream -- -max_len=8192 -max_total_time=1800 -print_final_stats=1
cargo +nightly fuzz run reexec_manifest -- -max_len=16384 -max_total_time=1800 -print_final_stats=1
```

Toolchain: Rust nightly `1.102.0-nightly (e25a27c33 2026-12-10)`, Cargo `1.102.0-nightly (17f7fa48a 2026-12-05)`, cargo-fuzz `0.13.2`. Exact per-run summaries, raw logs, instrumentation inventory, and corpus manifests are adjacent to this report.

## Limits

This campaign provides parser/decoder robustness evidence only. It does not prove PID 1 lifecycle safety, manager recovery, or overall system security; those require the separate fault-injection and Artix KVM evidence in the roadmap. These are not boot or performance benchmarks. No VM, GPU, GPU passthrough, or game test was run.
