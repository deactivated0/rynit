# Current-source host privacy syscall audit

This unprivileged Linux x86_64 run traced the current release binaries and
their fork, vfork, clone, and exec descendants. The tracer records
`socket(AF_INET|AF_INET6, ...)` and `connect()` calls whose sockaddr family is
IPv4 or IPv6. It does not infer behavior from imports or package metadata.

## Result

- Current release source: commit `ca06adc`.
- The Rynit user manager and the selected local helper scenario completed
  successfully across 22 traced processes.
- The trace observed **0 IPv4/IPv6 socket or connect calls** in that process
  tree.
- The scenario exercised `rynctl` status, list, reload, start, stop, and exit;
  started and stopped `rynlogd` as a user service; queried `rynlog` and
  `rynalyze`; and checked gaming status and migration help.
- The optional systemctl compatibility executable was run with `--help` only.
  Its operational path invokes `/usr/bin/rynctl`, which is not installed on
  this host; the host was left untouched.
- A positive control created an IPv4 socket and attempted a loopback connect;
  the tracer reported both calls. A Unix-domain socket control produced no
  IPv4/IPv6 event.

This is scoped runtime evidence. It does not prove that every manager mode,
optional helper command, service, D-Bus client, syslog receiver, or third-party
executable avoids networking. The trace covers socket creation and connect
syscalls in this process tree; it is not a packet capture or a claim about
other processes on the host.

## Build and reproduce

The release workspace was built with Rust
`1.102.0-nightly (e25a27c33 2026-12-10)` and Zig `0.17.1`. Build output,
Cargo cache, temporary files, user-manager state, and test state were kept on
Games2. The smoke script rejects state paths that resolve through symlinks or
onto another filesystem.

```sh
CC=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/cc-host-glibc \
CXX=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/cxx-host-glibc \
CARGO_HOME=/mnt/Games2/rynit/vm/state/cargo-home \
CARGO_TARGET_DIR=/mnt/Games2/rynit/vm/state/cargo-target-check \
TMPDIR=/mnt/Games2/rynit/vm/state/tmp \
RUSTFLAGS='-C linker=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/cc-host-glibc' \
cargo +nightly build --workspace --release --locked

python3 scripts/privacy-syscall-audit.py --expect-network=none -- \
  /usr/bin/bash scripts/privacy-runtime-host-smoke.sh \
  /mnt/Games2/rynit/vm/state/cargo-target-check/release \
  /mnt/Games2/rynit/vm/state
```

The tracer's expectation check was validated separately with a loopback IPv4
positive control and an AF_UNIX negative control. The complete smoke output is
retained locally at
`/mnt/Games2/rynit/vm/state/privacy-runtime-host-current-ca06adc.log` with
SHA-256 `cb38d46e7133971d6ae16d65c5c3590213f083209bc66b01c4c74db07e415941`.

## Limits

This was a native host functional audit, not a VM run. The Games2-local QEMU
bundle was not used, and `/dev/kvm` is not accessible to this account. A later
Artix TCG manager test is recorded in the
[current-source ExecReload report](../exec-reload-current-source-artix-tcg-r1/README.md).
This audit exercised the unprivileged user manager, not PID 1, system
services, or the Artix boot path. No GPU, game, passthrough, physical
deployment, or performance test was run.
