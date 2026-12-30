# Current-host ExecReload deadline follow-up

This functional check restores the `ExecReload=/usr/bin/false` fixture's
500 ms service deadline and runs it against the current manager source. It is
not a VM boot test or a performance benchmark.

## Results

- The exact `exec_reload_reports_failure_and_enforces_the_service_deadline`
  manager test passed 10 consecutive runs with the 500 ms fixture deadline.
  Each test case reported 0.17 seconds; the first Cargo invocation, including
  compilation, took 0.90 seconds.
- The full manager integration suite passed serially: 62 passed, 0 failed in
  39.20 seconds. The suite included the restored 500 ms ExecReload case and
  all path activation tests.
- `cargo fmt --all -- --check` and `git diff --check` passed.

## Environment and reproduction

- Rynit source base: `74c293f`; this report accompanies a test-only fixture
  change restoring `TimeoutStartSec=500ms`.
- Host: Linux `7.4.0-lfs-x86_64`, x86_64.
- Rust: `1.102.0-nightly (e25a27c33 2026-12-10)`.
- C linker: Games2 Zig `0.17.1` wrapper.
- Cargo target output and temporary test data: direct paths under
  `/mnt/Games2/rynit/vm/state/`.
- Full repeated-test log: `/mnt/Games2/rynit/vm/state/exec-reload-500ms-current-host.log`
  (SHA-256 `674e5f0014ff297a078903057d9b182c910917a46caadc7e88071395d0958eb7`).

Use direct physical Games2 paths for test temporary data. In this checkout,
`vm/state` is a symlink; putting test roots below that symlink makes the
path-activation tests stop at the symlink because those watches intentionally
do not follow symlink components. The failed run with the symlinked temporary
path produced five path-test timeouts. Repeating the suite with
`TMPDIR=/mnt/Games2/rynit/vm/state/tmp` passed all 62 tests. This was a test
environment path issue, not a Rynit path-watcher regression.

The historical package-check failure remains undiagnosed: its retained trace
does not contain the failing `rynctl` stderr. These current-source passes
demonstrate that the 500 ms case is reproducible and currently passes; they do
not identify the missing historical error message or prove its cause.

Example focused command (keep target and temporary paths on Games2):

```sh
CC=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/cc-host-glibc \
CXX=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/cxx-host-glibc \
CARGO_HOME=/mnt/Games2/rynit/vm/state/cargo-home \
CARGO_TARGET_DIR=/mnt/Games2/rynit/vm/state/cargo-target-check \
TMPDIR=/mnt/Games2/rynit/vm/state/tmp \
RUSTFLAGS='-C linker=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/cc-host-glibc' \
cargo +nightly test --locked -p rynit --test manager \
  exec_reload_reports_failure_and_enforces_the_service_deadline \
  -- --exact --test-threads=1
```

No GPU, passthrough, physical deployment, or KVM timing test was run.
