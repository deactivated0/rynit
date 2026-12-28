# Current-source host validation r3

This report covers two mount-table resource changes. Early boot discovery
streams `/proc/self/mountinfo` and stops after it finds the seven API mount
entries it needs. Shutdown reads at most 4 MiB before sorting paths for the
unmount pass.

## Result

The full workspace `--all-targets` suite passed 399 tests: Rynit 348,
compatibility 5, gaming policy 24, and migration 22. All 55 manager
integration tests passed. Four focused tests cover mount matching, early
termination, read errors before a complete set, and the shutdown byte limit.
Formatting and strict workspace Clippy passed across all targets.

If shutdown mount metadata exceeds 4 MiB, the helper returns an error before
performing any unmount. The manager logs that root was not remounted read-only
and continues its reboot path. This bounds PID 1's shutdown input but skips
Rynit's orderly unmount pass for an extreme mount table. No mount-table size,
allocation count, or boot/shutdown latency comparison was measured.

## Configuration and limits

- Source commit: `69de4a5`
- Rust and Cargo: `1.101.0`
- Host: x86_64 Linux
- C compiler and Rust linker: Games2 Zig 0.17.1 wrapper targeting host glibc
  2.44
- Cargo target directory: ignored local VM state on Games2
- VM and acceleration: none; this was a host test run
- Current KVM boot samples: 0
- Performance benchmark sample: none

The account cannot access `/dev/kvm`, so no current boot timing was collected.
TCG is reserved for functional VM checks. No GPU, passthrough, or gaming test
was run.

## Reproduction

With Rust 1.101.0 and the Games2 Zig wrapper configured as Cargo's linker:

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --all-targets --quiet
```

The workspace result and code checks are correctness evidence only. They do
not prove a performance improvement.
