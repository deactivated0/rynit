# Current-source host privacy syscall audit

## Current-source rerun

On the current tree at `5e387cd`, the same audited scenario was rerun against
the release binaries in the Games2-local Cargo target directory. Source and
auditor-script comparison against the original `34846e1` audit showed that
the only intervening Rust behavior change was `rynalyze overhead`'s
clock-tick query; the `rustix` `param` feature was enabled for that API.
The user-manager/helper process tree again completed across 22 traced
processes with zero IPv4/IPv6 socket or connect events. The loopback positive
control again produced two events, and the AF_UNIX negative control produced
zero.

The rerun output remains on Games2 at
`/mnt/Games2/rynit/vm/state/privacy-runtime-host-current-5e387cd-r1.log`;
its SHA-256 is
`651fb976bd94f1bf120cbbc43918ef708eb9b8d9ffec289f1138281d2d9704a3`.
This rerun uses the tracked audit scripts and changes no host-installed
binaries or settings.

## Result

The original run used source checkpoint `34846e1`. The repository's
ptrace-based auditor traced the Rynit user manager and its fork, clone, and
exec process tree while the checked-in smoke script exercised selected
management and helper commands. The current-source rerun above uses `5e387cd`.

| Check | Processes traced | IPv4/IPv6 `socket` or `connect` events |
|---|---:|---:|
| Rynit user manager and selected helpers | 22 | 0 |
| IPv4 loopback positive control | 1 | 2 |
| AF_UNIX negative control | 1 | 0 |

The manager scenario returned successfully and covered `rynctl` status,
`list-units`, `daemon-reload`, starting/stopping `rynlogd`, `rynlog --json`,
`rynalyze time`, `rynit-gaming status`, `rynit-migrate --help`, and
`systemctl --help`. The systemctl operation path was not exercised: the
optional translator requires an installed `/usr/bin/rynctl`, which was not
present on the host. No host binary was installed.

This is a scoped runtime observation, not proof that every command or manager
mode avoids network calls. It watches IPv4/IPv6 socket creation and connect
syscalls in the traced process tree. It is not a packet capture and says
nothing about third-party services, configured socket-activated listeners,
other host processes, or all Rynit integrations.

## Reproduction

The original release build used Rust `1.102.0-nightly
(e25a27c33 2026-12-10)` and Zig `0.17.1`, with build and runtime state on
Games2. The command below expects the selected source revision to be checked out in a
Games2-local worktree and the local toolchain paths from the existing
privacy-runtime report.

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

The retained local trace summary is
`/mnt/Games2/rynit/vm/state/privacy-runtime-host-current-34846e1.log`.
Its SHA-256 is
`8cdddb9c9b5e67cda87e29ffd9406d9b0d84ce74f94c5a89ceb036a22995b925`.
The trace includes the positive and negative control output shown above.

The three checks can also be repeated individually:

```sh
python3 scripts/privacy-syscall-audit.py --expect-network=present -- \
  python3 -c 'import socket; s=socket.socket(socket.AF_INET, socket.SOCK_STREAM); s.connect_ex(("127.0.0.1", 9)); s.close()'

python3 scripts/privacy-syscall-audit.py --expect-network=none -- \
  python3 -c 'import socket; s=socket.socket(socket.AF_UNIX, socket.SOCK_STREAM); s.close()'
```

## Limits

This audit used the unprivileged user manager on the host. It did not exercise
PID 1, system-manager mode, the Artix boot path, all commands, or all bundled
helpers. KVM was not used. It establishes no boot, gaming, or performance
result. See the [privacy policy](../../../docs/privacy.md) and the
[earlier audit report](../privacy-runtime-current-host-r1/README.md) for
adjacent evidence and limits.
