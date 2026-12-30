# Current-source all-feature workspace validation

## Result

- Source checkout: `a3f6268` (the changes since `ca06adc` are documentation
  and audit scripts; Rust source was unchanged).
- The locked, serial Rust workspace test run with every Cargo feature enabled
  exited successfully. A separate `--list` invocation enumerated 440 test
  cases. The manager integration target passed all 62 tests, including
  `exec_reload_reports_failure_and_enforces_the_service_deadline` with its
  current 500 ms fixture deadline.
- `cargo clippy --workspace --all-targets --all-features --locked -- -D
  warnings` passed.
- `cargo fmt --all -- --check` passed using the installed default toolchain.
- Build output, temporary test data, and LLVM profile files were directed to
  `/mnt/Games2/rynit/vm/state/`.

## PGO feature requirement

The `pgo-dump` feature references LLVM's `__llvm_profile_write_file` ABI.
An initial all-features test invocation without compiler profile generation
failed at link time with that symbol unresolved. The complete test run passed
when built with `-C profile-generate` and `LLVM_PROFILE_FILE` directed to
Games2. This is a build-invocation requirement for the PGO feature, not a
passing result from the initial attempt.

## VM limits

This was a host test run, not guest validation. QEMU executables are absent
from `PATH`, and `/dev/kvm` is not readable by the session account. No VM boot,
Artix package check, performance benchmark, or GPU test was run in this
validation.

## Reproduction

Run from the repository root. The Games2 Zig tool bundle provides the C
compiler and archiver needed by the optional mimalloc feature:

```sh
STATE=/mnt/Games2/rynit/vm/state
mkdir -p "$STATE/pgo-test-profiles"
CC="$STATE/tools/zig-0.17.1/cc-host-glibc" \
CXX="$STATE/tools/zig-0.17.1/cxx-host-glibc" \
AR="$STATE/tools/zig-0.17.1/ar" \
RANLIB="$STATE/tools/zig-0.17.1/ranlib" \
CARGO_HOME="$STATE/cargo-home" \
CARGO_TARGET_DIR="$STATE/cargo-target-check" \
TMPDIR="$STATE/tmp" \
LLVM_PROFILE_FILE="$STATE/pgo-test-profiles/%p-%m.profraw" \
RUSTFLAGS="-C linker=$STATE/tools/zig-0.17.1/cc-host-glibc -C profile-generate=$STATE/pgo-test-profiles" \
cargo +nightly test --workspace --all-features --locked -- --test-threads=1
```

Then run formatting and strict lint checks:

```sh
cargo fmt --all -- --check
CC="$STATE/tools/zig-0.17.1/cc-host-glibc" \
CXX="$STATE/tools/zig-0.17.1/cxx-host-glibc" \
AR="$STATE/tools/zig-0.17.1/ar" \
RANLIB="$STATE/tools/zig-0.17.1/ranlib" \
CARGO_HOME="$STATE/cargo-home" \
CARGO_TARGET_DIR="$STATE/cargo-target-check" \
TMPDIR="$STATE/tmp" \
RUSTFLAGS="-C linker=$STATE/tools/zig-0.17.1/cc-host-glibc" \
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
```
