# Socket-activation handoff fuzz, v6

## Coverage

The v6 envelope adds socket activation state to the existing bounded handoff projections. It records each socket watch source, owning socket unit, trigger target, one-shot `epoll` armed state, and pathname Unix-socket device/inode identity. It also records each `Accept=yes` target queue as ordered descriptor numbers. Validation cross-checks activation descriptor ownership, accepted-connection FD ownership, and queue counts against the unit lifecycle records. The encoder writes v6; the decoder retains v5 support, while rejecting v5 snapshots that contain accepted-connection FDs without queue ordering.

This is state capture and codec validation only. No descriptor transfer, epoll reconstruction, restore path, or `daemon-reexec` execution is implemented.

## Fuzz results

The unprivileged Rust nightly / cargo-fuzz campaign ran for 61 seconds on x86_64 Linux. It completed 2,344,946 inputs at 38,441 inputs/second average, with final coverage 3,058, feature count 6,231, and peak RSS 424 MiB. LibFuzzer reported 202 new corpus units; 189 new minimized files were added to the checked-in corpus. No crash artifacts or sanitizer diagnostics were produced. The exact run log, exit status, original 1,349-file seed manifest and archive, source hashes, toolchain details, and empty artifact listings are in `raw/`.

The expanded 1,538-file corpus passed a separate 100,000-iteration replay in 2 seconds, with exit code 0, coverage 3,054, and feature count 6,206. Its log and artifact listing are also retained.

## Reproduction

The first command reproduces the recorded 1,349-file starting corpus from the archived seed set. The expanded replay uses the checked-in corpus after adding the 189 campaign seeds.

```sh
mkdir -p /tmp/rynit-v6-seeds /tmp/rynit-v6-artifacts
tar -xf benchmarks/results/reexec-socket-activation-v6-fuzz-r1/raw/seed-corpus.tar -C /tmp/rynit-v6-seeds
CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run reexec_handoff /tmp/rynit-v6-seeds -- \
  -max_total_time=60 -max_len=65536 -print_final_stats=1 \
  -artifact_prefix=/tmp/rynit-v6-artifacts/

mkdir -p /tmp/rynit-v6-expanded /tmp/rynit-v6-replay-artifacts
cp -a fuzz/corpus/reexec_handoff/. /tmp/rynit-v6-expanded/
CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run reexec_handoff /tmp/rynit-v6-expanded -- \
  -runs=100000 -max_len=65536 \
  -artifact_prefix=/tmp/rynit-v6-replay-artifacts/
```

## Limits

These results cover the snapshot codec and fuzz corpus, not a running PID 1 handoff. The Artix KVM socket activation and Dinit recovery checks are recorded separately in [the KVM report](../reexec-socket-activation-v6-kvm-r1/README.md). No GPU or gaming benchmark was run.
