# Current-source ExecReload diagnostic

This report records a current-source host test run after expanding the
`ExecReload` integration test's failure diagnostics. The update adds captured
`rynctl` output to the setup, start, active-state, and stop assertions. It does
not change any expected exit status, error text, or timeout.

## Result

The full workspace `--all-targets` test command passed 396 tests: Rynit 345,
compatibility 5, migration 22, and gaming policy 24. All 55 Rynit manager
integration tests passed, including
`exec_reload_reports_failure_and_enforces_the_service_deadline`. This run also
built and tested the PAM session example target. A new integration check loads
the shipped system target and logger service, confirms `rynlogd` stays
inactive, and verifies no persistent archive directory is created. `cargo fmt
--all -- --check` passed, and strict workspace Clippy passed across all targets
with `-D warnings`.

The core library tests verify archive directories are created with mode
`0700`, while writer/archive locks and active and sealed segments use `0600`.
They also verify that readers and writers reject an existing archive directory
with group or other permission bits set.

The direct test exercises a failed reload command with a 5-second deadline and
a separate 100-millisecond reload timeout. Both behaviors passed. This run
does not restore the earlier 500-millisecond setting and does not reproduce
the original package-check failure.

## Configuration and limits

- Source commit: `98e0250`
- Rust and Cargo: `1.101.0`
- Host: x86_64 Linux
- C compiler and Rust linker: Zig 0.17.1 wrapper targeting host glibc 2.44,
  stored on Games2
- Cargo target directory: ignored local VM state on Games2
- VM and acceleration: none; this was a host test run, not an Artix guest run
- KVM performance samples: none

The original failure's `rynctl` stderr was not included in its saved serial
trace. A second retained trace identifies the failing check: the command
returned status 1, then the expected stderr-message assertion failed. Since
the old assertion did not print the stderr, the actual returned text remains
unknown. Later Artix TCG reruns with the original 500-millisecond case and the
recorded 50-attempt TCG probe passed. A current-source host manager suite also
passed 59/59 tests with 32 test threads. These non-reproductions do not
establish the original failure's cause. See the
[parallel host run](../exec-reload-parallel-host-r1/README.md). This report is
correctness evidence only and contains no boot or performance comparison.

## Reproduction

With Rust 1.101.0, Zig 0.17.1, and the existing Games2 linker wrapper
configured for Cargo:

```sh
cargo test --locked --workspace --lib --bins --tests --quiet
cargo fmt --all -- --check
cargo test --locked --workspace --all-targets --quiet
cargo clippy --locked --workspace --all-targets -- -D warnings
```

The first all-targets attempt used the default Zig glibc target and failed to
link the host's newer `libpam.so`. The rerun used a local Zig wrapper targeting
the host's glibc 2.44 ABI and passed. No system package or host configuration
was changed.

The report does not include VM images, traces, package archives, or local
build artifacts.
