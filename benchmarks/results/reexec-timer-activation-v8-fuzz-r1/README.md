# Timer activation handoff v8 fuzz campaign

## Coverage

The v8 handoff adds a bounded timer activation section. Each live timerfd record stores its source and unit, `CLOCK_REALTIME` or `CLOCK_BOOTTIME` domain, three absolute deadline slots, repeat interval, and persistent calendar catch-up timestamps. The manifest assigns timerfds a dedicated descriptor role. Validation rejects unowned or mismatched timer descriptors, clock/deadline combinations that cannot be produced by the runtime, corrupt lengths, and duplicate source tokens. A fired one-shot timer may be disarmed with no remaining deadline. Older v5, v6, and v7 snapshots remain readable when they contain no timer descriptors that the older format cannot represent.

This campaign exercises the bounded codec and cross-section validation. It does not transfer timerfds or perform PID 1 image restoration.

## Fuzz results

Rust nightly 1.102.0-nightly and cargo-fuzz 0.13.2 ran on x86_64 Linux. The seeded 61-second campaign completed **2,626,506 inputs** (43,057 inputs/second average), with coverage **3,474**, feature count **6,811**, and peak RSS **430 MiB**. LibFuzzer added 22 novel corpus files to the 1,637-seed initial corpus. No crash artifacts or sanitizer diagnostics were produced.

A 100,000-run replay of the resulting 1,659-seed corpus exited 0 (coverage 3,464, feature count 6,785, peak RSS 339 MiB). Ten additional unique files from that replay were added to the checked-in corpus, which now has 1,669 seeds. A second 100,000-run replay exited 0 (coverage 3,464, feature count 6,785, peak RSS 333 MiB); it emitted nine additional unique transient candidates, retained in `raw/final-replay-candidates.tar` and not added to the canonical corpus. The artifact directory contained no crashes.

The initial seed archive, seed count, toolchain, source hashes, campaign and replay logs/exit statuses, added-seed names and hashes, transient candidates, and backing-image hashes are retained under `raw/`.

## Reproduction

```sh
mkdir -p /tmp/rynit-v8-corpus /tmp/rynit-v8-artifacts
tar -xf benchmarks/results/reexec-timer-activation-v8-fuzz-r1/raw/seed-corpus.tar \
  -C /tmp/rynit-v8-corpus
CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run reexec_handoff \
  /tmp/rynit-v8-corpus -- -max_total_time=60 -max_len=65536 \
  -print_final_stats=1 -artifact_prefix=/tmp/rynit-v8-artifacts/

CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run reexec_handoff \
  fuzz/corpus/reexec_handoff -- -runs=100000 -max_len=65536 \
  -print_final_stats=1 -artifact_prefix=/tmp/rynit-v8-artifacts/
```

The Artix PID 1 activation and Dinit recovery checks are recorded separately in [the KVM report](../reexec-timer-activation-v8-kvm-r1/README.md).
