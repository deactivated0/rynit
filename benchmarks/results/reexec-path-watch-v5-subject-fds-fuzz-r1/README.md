# Path-watch handoff fuzz campaign, Artix snapshot v5

## Scope

This campaign fuzzes the bounded v5 handoff envelope decoder and its cross-section identity and descriptor-ownership checks. The envelope includes the path-watch section: route labels, inotify watch IDs, observed device/inode pairs, last-fire monotonic time, and the pinned parent/directory descriptor references. It does not execute PID 1 re-exec, transfer descriptors, or restore a manager.

## Campaign

The unprivileged `cargo-fuzz` run used Rust nightly `1.102.0-nightly (e25a27c33 2026-12-10)` and cargo-fuzz `0.13.2` on x86_64 Linux. It ran for 61 seconds and completed 4,397,304 inputs (72,086 inputs/second average), with final coverage 2,155 and feature count 4,184. Peak process RSS was 330 MiB. The log reported 25 new corpus units; 17 new minimized files were written to the staged corpus. No crash artifacts or sanitizer findings were produced. Exact output and the pre-run seed hashes are in `raw/`.

The staged corpus contained 1,331 files before the run. It included 64 generated seeds that were absent from the then-current 1,267-file checked-in corpus. After the campaign, the staged corpus contained 1,348 files. Those 64 staged seeds and the 17 new campaign seeds were added to `fuzz/corpus/reexec_handoff/`; the checked-in corpus now contains 1,348 files. The manifests `raw/seed-corpus.sha256`, `raw/corpus-additions.sha256`, and `raw/expanded-seed-corpus.sha256` record those exact inputs and hashes.

The expanded 1,348-file corpus was replayed for 100,000 additional fuzz iterations (1 second reported by libFuzzer), with exit code 0 and no crash artifacts. This replay verifies the expanded seeds remain acceptable inputs to the target; it is not a PID 1 restore test.

## Reproduction

From the repository root, with the checked-in corpus and nightly Rust/cargo-fuzz installed:

```sh
mkdir -p /tmp/rynit-fuzz-artifacts
CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run reexec_handoff fuzz/corpus/reexec_handoff -- \
  -max_total_time=60 -max_len=65536 -print_final_stats=1 \
  -artifact_prefix=/tmp/rynit-fuzz-artifacts/
```

The original campaign used the staged 1,331-file snapshot recorded in `raw/seed-corpus.sha256`; its exact run log is `raw/fuzz.log`. The post-run corpus is retained in the repository and hashed in `raw/expanded-seed-corpus.sha256`.

## Limits

These results apply only to the bounded snapshot codec and the recorded input corpus. They do not demonstrate safe or functional `rynctl daemon-reexec`: the runtime still lacks a quiescence barrier, complete descriptor transfer, epoll reconstruction, and restore logic. There was no GPU or gaming benchmark. Related Artix boot and Dinit recovery evidence is recorded in [the KVM report](../reexec-path-watch-v5-subject-fds-kvm-r1/README.md).
