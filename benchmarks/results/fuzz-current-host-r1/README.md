# Current-source host fuzz smoke campaign

This is an unprivileged host fuzz run of four checked-in Rynit fuzz targets.
It is not a VM boot test or a performance benchmark.

## Result

Four coverage-guided runs completed 100,000 iterations each, for 400,000
iterations total. No crash artifact or assertion failure was reported.

| Target | Input limit | Iterations | Final coverage counters | Final feature count |
| --- | ---: | ---: | ---: | ---: |
| Unit parser and graph compiler | 16,384 bytes | 100,000 | 1,498 | 3,502 |
| IPC request decoder | 2,048 bytes | 100,000 | 45 | 139 |
| Log stream decoder | 8,192 bytes | 100,000 | 393 | 925 |
| Re-exec handoff decoder | 65,536 bytes | 100,000 | 1,872 | 3,449 |

The run used `--sanitizer none`. LibFuzzer coverage instrumentation and the
targets' assertions remained enabled, but AddressSanitizer and other runtime
sanitizers were not active. An AddressSanitizer build was attempted; the
Games2 Zig linker wrapper rejected Rust nightly's ASan runtime archive before
the fuzzer could start. These runs therefore add input robustness coverage,
not sanitizer evidence or a memory-safety proof.

## Setup and reproduction

- Rynit source commit: `f0ea418`
- Host: x86_64 Linux, AMD Ryzen 5 3600, kernel `7.4.0-lfs-x86_64`
- Rust: `1.102.0-nightly (e25a27c33 2026-12-10)`
- cargo-fuzz: `0.13.2`
- Corpus seeds: the four checked-in target corpora, copied before each run
- Build output, temporary files, generated corpora and artifacts: Games2
- GPU, passthrough, and VM tests: not run

The repository script validates that its state directory and configured Cargo
cache paths are on the same filesystem as the checkout, then keeps each
working corpus and crash-artifact directory below that state path. On a host
with standard C/C++ toolchains and the required Rust nightly components, run:

```sh
scripts/fuzz-smoke.sh --runs 100000
```

For a host where AddressSanitizer cannot link, the coverage-only command is:

```sh
scripts/fuzz-smoke.sh --sanitizer none --runs 100000
```

The complete console log from this run is retained locally at
`/mnt/Games2/rynit/vm/state/fuzz-smoke-20261230.log` with SHA-256
`479bc8f88bffefe0ea9b0113b094dc2537088150915ac1af7a8ce00039a2b81f`.
Generated corpus additions were kept outside the repository.
