# Current-source ExecReload diagnostic

This report records a current-source host test run after expanding the
`ExecReload` integration test's failure diagnostics. The update adds captured
`rynctl` output to the setup, start, active-state, and stop assertions. It does
not change any expected exit status, error text, or timeout.

## Result

The workspace test command passed 390 tests: Rynit 339, compatibility 5,
migration 22, and gaming policy 24. All 54 Rynit manager integration tests
passed, including `exec_reload_reports_failure_and_enforces_the_service_deadline`.
`cargo fmt --all -- --check` passed, and strict workspace Clippy passed with
`-D warnings`.

The direct test exercises a failed reload command with a 5-second deadline and
a separate 100-millisecond reload timeout. Both behaviors passed. This run
does not restore the earlier 500-millisecond setting and does not reproduce
the original package-check failure.

## Configuration and limits

- Source commit: `0a935fb`
- Rust and Cargo: `1.101.0`
- Host: x86_64 Linux
- C compiler and Rust linker: the existing Zig 0.17.1 wrapper on Games2
- Cargo target directory: ignored local VM state on Games2
- VM and acceleration: none; this was a host test run, not an Artix guest run
- KVM performance samples: none

The original failure's `rynctl` stderr was not included in its saved serial
trace, so its failing assertion and returned error cannot be reconstructed.
The later Artix TCG reruns with the original 500-millisecond
case and the recorded 50-attempt TCG probe passed, but those non-reproductions
do not establish the original failure's cause. Its root cause remains
unconfirmed. This report is correctness evidence only and contains no boot or
performance comparison.

## Reproduction

With Rust 1.101.0, Zig 0.17.1, and the existing Games2 linker wrapper
configured for Cargo:

```sh
cargo test --locked --workspace --lib --bins --tests --quiet
cargo fmt --all -- --check
cargo clippy --locked --workspace --lib --bins --tests -- -D warnings
```

The report does not include VM images, traces, package archives, or local
build artifacts.
