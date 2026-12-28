# Current-source host validation r2

This report covers the current source after changing early API mount discovery
to read `/proc/self/mountinfo` one entry at a time. The scanner stops after it
finds all seven mountpoint/filesystem pairs needed for early setup. It no
longer retains the complete mountinfo file in a `String` on this boot path.

## Result

The full workspace `--all-targets` suite passed 398 tests: Rynit 347,
compatibility 5, gaming policy 24, and migration 22. All 55 manager
integration tests passed. Three early-mount parser tests passed, including
checks that the reader stops after finding all required entries and propagates
an I/O failure if the entries are incomplete. Formatting and strict workspace
Clippy passed across all targets.

The scanner retains a buffered reader and the current line, rather than the
entire mountinfo text. This is a resource-use improvement by construction; no
startup latency, allocation count, or RSS comparison was measured. The
original `ExecReload` package-check failure remains unreproduced and its root
cause remains unconfirmed; see the [separate diagnostic](../exec-reload-current-source-r1/README.md).

## Configuration and limits

- Source commit: `016cd62`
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
not prove a boot-time improvement.
