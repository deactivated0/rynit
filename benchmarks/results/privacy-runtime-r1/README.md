# Runtime privacy and output isolation check

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

**Result: passed on 2026-12-28.** This is functional privacy evidence under
QEMU TCG, not a performance benchmark.

## Environment and method

The scenario used an Artix Linux x86_64 root image with SHA-256
`1ea0a087169f7aaca3bfc5b74f5a6fc2c66514cd4b09b54c0c0b754ad47870be`.
QEMU 11.1.3 ran four vCPUs and 4096 MiB under TCG with a Q35 machine and a
12 GiB VirtIO QCOW2 disk. The harness removed QEMU's network backend and
network device. All writable guest changes were in a disposable overlay on
Games2; that overlay was removed after the guest shut down. The base image
was read through the QCOW2 backing relationship and was not used as the
writable test disk.

The guest init mounted tracefs and enabled the `sys_enter_socket` tracepoint
for address families `AF_INET` (2) and `AF_INET6` (10). Before Rynit started,
the setup attempted a TCP connection to loopback port 1 and required the
trace to record its socket creation. It cleared the trace and then executed
Rynit as PID 1. The filter remained active through the test and was checked
before orderly shutdown.

## Observed results

- The positive control proved the trace filter detected an IPv4 socket call.
- No IPv4 or IPv6 socket creation was recorded after the trace reset, across
  the manager and test child processes (`inet_sockets=0`).
- `CaptureOutput=no` created no PID 1 capture pipes; the service's standard
  output and error pointed to `/dev/null`. Its messages were absent from the
  in-memory ring and persistent archive.
- Default output capture created the expected two pipes. The service's
  stderr appeared in the in-memory ring and persisted archive.
- `rynalyze time`, `rynalyze critical-chain`, the optional `systemctl`
  translator's `is-active`, an unprivileged `rynctl gaming status`, and
  `rynctl migrate --help` completed.
- `rynctl daemon-reexec` preserved both test service PIDs and the captured
  stream. `rynlogd` wrote the captured record and stopped cleanly.
- The target reached readiness; QEMU exited with status 0 after
  `RYNIT_SHUTDOWN_SYNCED forced=false root_read_only=true
  managed_mounts_remaining=0`.

The trace proves that this scenario did not create an IPv4 or IPv6 socket
after Rynit started. The guest had no network device, so this run did not
attempt external communication. It does not cover every optional service,
third-party service executable, configured syslog receiver, or D-Bus client.
Service programs retain their own network behavior. TCG elapsed times in the
local harness output are excluded from performance results.

## Reproduction

Run from the repository root with the Artix root image and release binaries
on Games2:

```sh
RYNIT_LAB_STATE=/mnt/Games2/rynit/vm/state \
RYNIT_LAB_ACCEL=tcg \
python3 benchmarks/privacy_output.py \
  --base /mnt/Games2/rynit/vm/state/artix.release.qcow2 \
  --bin-dir /mnt/Games2/rynit-goal-work/target/release
```

The test ran with Rynit 1.0.0 release executables from production source
commit `22480c5bdc95076987f797afc881c2fcd7319541`. That source statement was
current when this run completed. Later production changes make this a
historical result; the current-source rerun is in the
[R2 report](../privacy-runtime-r2/README.md). The scenario and guest-init scripts and
the tested artifacts are identified by SHA-256 below. The final serial logs
and lab JSON remain local at
`/mnt/Games2/rynit/vm/state/privacy-output-5jqk4i__/`; they are not committed.

| Artifact | SHA-256 |
| --- | --- |
| `vm/state/artix.release.qcow2` base image | `1ea0a087169f7aaca3bfc5b74f5a6fc2c66514cd4b09b54c0c0b754ad47870be` |
| `benchmarks/privacy_output.py` | `d79f622f0fda1774a97e7f60989f8364a59b1054d3c60867a8c22b24bd85f03d` |
| `vm/guest-privacy-output.sh` | `e5fb281b8382608b76b51426ceb5fb8d6bbab282c83db0706a8fcbe24ab6195b` |
| `rynit` | `88e7859db1ca2483b89bf6a905852228b34985e9c4bab29bcdaad543343566cd` |
| `rynctl` | `429c4667515f686063dcdbdd3b1dcf13b7a068f13b1d05bb77eb24a0eb1cf5df` |
| `rynlog` | `08d0f51645d50f50f44f383ecd5b44a3243a9a787fda715c1fbd4e507a0309b1` |
| `rynlogd` | `77b9214f7d9337d94a7477a20f8abe8567ab2f61004ac2d354226bfbc89deed3` |
| `rynalyze` | `2aa4d899cb235cbee422fd9ac3c776d46498ca393ae9e340d3abed979d129e4d` |
| `systemctl` translator | `1f0f23d91f47d52e062e609851ecf4b18568750824eeed06385df0ab2d2093de` |
| `rynit-gaming` | `f0a10453032275baf91d2c9b5f88e01ccc91bd8753789b98a08201056403a0b7` |
| `rynit-migrate` | `6b604d5f2b64ad2e39c97bd7b88c06ec7bed114f6978168c8c330b00bb0051b6` |
| setup serial log (local only) | `cdce99155b3a41123b06897bfd1c47b3d8d5e09cbf761b6ed95ffc64f66207cf` |
| test serial log (local only) | `29f8b6e67dc173ee50034dfda2f00ebbb31df5fa908f971bfddf1522d1bae97d` |

After the scenario passed, an offline workspace rebuild was attempted with
the Cargo cache and target directory on Games2. That attempt could not start
build scripts because this host has no `cc` executable. It did not modify the
tested release binaries. A fresh rebuild in the Artix guest remains a
separate validation item.
