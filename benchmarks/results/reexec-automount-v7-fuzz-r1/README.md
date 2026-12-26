# Automount handoff v7 fuzz campaign

## Coverage

The v7 envelope adds bounded autofs watch records for pending mount/expiry requests, request tokens, and monotonic retry timestamps. It cross-checks each automount source/unit against both activation FDs and rejects older envelope versions when they contain an automount control FD but no corresponding state record. The v6 socket queue seed that omits its independent automount source is deliberately rejected; valid v5 and v6 compatibility paths and the v7 pending-request seed are covered by unit tests.

## Fuzz results

The unprivileged Rust nightly / cargo-fuzz campaign ran for 61 seconds on x86_64 Linux. It completed **3,425,516 inputs** (56,156 inputs/second average), with final coverage **3,350**, feature count **6,672**, and peak RSS **438 MiB**. LibFuzzer reported 103 new corpus units; 84 new minimized files were copied into the checked-in corpus. No crash artifacts or sanitizer diagnostics were produced.

The checked-in corpus grew from 1,539 to 1,623 seeds after the campaign and its additions. A 100,000-iteration replay found and added 19 more seeds, producing a 1,642-file corpus. A second 100,000-iteration replay of that corpus completed with exit code 0, coverage 3,341, feature count 6,641, and peak RSS 327 MiB; it emitted 17 additional transient candidate corpus files in the replay workspace. The replay artifact directory was empty.

The initial corpus archive and manifest, campaign and replay logs, toolchain, source hashes, campaign additions, and exit statuses are retained under `raw/`.

## Reproduction

```sh
mkdir -p /tmp/rynit-v7-seeds /tmp/rynit-v7-artifacts
tar -xf benchmarks/results/reexec-automount-v7-fuzz-r1/raw/seed-corpus.tar \
  -C /tmp/rynit-v7-seeds
CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run reexec_handoff \
  /tmp/rynit-v7-seeds -- -max_total_time=60 -max_len=65536 -print_final_stats=1 \
  -artifact_prefix=/tmp/rynit-v7-artifacts/

mkdir -p /tmp/rynit-v7-final-corpus /tmp/rynit-v7-final-artifacts
cp -a fuzz/corpus/reexec_handoff/. /tmp/rynit-v7-final-corpus/
CARGO_TARGET_DIR=/tmp/rynit-fuzz-target cargo +nightly fuzz run reexec_handoff \
  /tmp/rynit-v7-final-corpus -- -runs=100000 -max_len=65536 -print_final_stats=1 \
  -artifact_prefix=/tmp/rynit-v7-final-artifacts/
```

These results validate the codec, not runtime image replacement. The Artix automount/socket behavior and Dinit recovery checks are recorded separately in [the KVM report](../reexec-automount-v7-kvm-r1/README.md).
