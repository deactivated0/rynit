# Current-source runtime privacy and output check

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

**Result: passed on 2026-12-28.** This is functional privacy evidence under
QEMU TCG, not a performance benchmark.

## Environment and method

The test used an Artix x86_64 guest with QEMU 11.1.3, four vCPUs, 4096 MiB,
and a 12 GiB VirtIO QCOW2 disk. Both guest runs used TCG and omitted QEMU's
network backend and network device. The test overlay was created above
`vm/state/artix-rynctl-redact-r2.qcow2` on Games2; neither backing image was
used as a writable disk. The overlay was retained under
`vm/state/privacy-output-dyth2gfi/` with serial and JSON evidence.

The guest mounted tracefs and enabled the `sys_enter_socket` tracepoint for
`AF_INET` and `AF_INET6`. A loopback connection attempt before Rynit startup
was the positive control. After clearing the trace, the probe executed Rynit
as PID 1 and left the filter active until shutdown.

## Results

- The positive control was detected. No IPv4 or IPv6 socket creation was
  recorded after the reset (`inet_sockets=0`) across Rynit and the selected
  test children.
- `rynctl cat` returned the inline test environment value as before.
  `rynctl cat --redact` returned `RYNIT_PRIVACY_TEST_TOKEN=[REDACTED]` and
  omitted the fixture value. `rynctl show` omitted that environment value.
  The fixture value was not printed in the serial trace.
- `CaptureOutput=no` created no PID 1 capture pipes and sent service output
  to `/dev/null`; captured text was absent from the ring and archive. Default
  capture created two pipes, and its test output reached the ring and archive.
- The selected `rynalyze`, systemctl translator, unprivileged gaming status,
  and migration help commands completed. PID 1 re-execution preserved both
  test service PIDs and the captured stream.
- Rynit reached the test target and powered off with `forced=false`, root
  read-only, zero managed mounts, and QEMU status 0.

The guest had no network device, so this verifies no attempted IPv4/IPv6
socket creation in this scenario; it does not test external connectivity.
It does not cover every optional service, third-party command, configured
syslog receiver, or D-Bus client. No performance result is derived from TCG
elapsed times.

## Reproduction

The host release binaries were rebuilt from the Rust workspace at commit
`bb801225918dcda32ef24f2c1a50a34e00fe7fa3` with Rust `1.101.0` and stored on
Games2 under `vm/state/build/privacy-runtime-r2/release/`. The run command
was:

```sh
RYNIT_LAB_STATE=/mnt/Games2/rynit/vm/state \
RYNIT_LAB_ACCEL=tcg \
python3 benchmarks/privacy_output.py \
  --base vm/state/artix-rynctl-redact-r2.qcow2 \
  --bin-dir vm/state/build/privacy-runtime-r2/release
```

The base image is a linked overlay. Its SHA-256 is
`7e26294a8059e343dfbf34b1648f5c7f6d2ebca1dc0377e0d116b7c03ee7d35a`; its
backing image `artix-execreload-fix-validation-20261228.qcow2` has SHA-256
`810a6ae0f03586b90de3806bb1df62ac18cb4ac14344d75bd634d4342cd0a217`.

| Artifact | SHA-256 |
| --- | --- |
| `benchmarks/privacy_output.py` | `d782889b5383337ae3956c82085c7884a143cb0c5c0274c5f7c8483b7f3240d5` |
| `vm/guest-privacy-output.sh` | `b571d656ff6bd37d061309c1eaf3b7f080e7aa3edb32b360305e98db63b1af95` |
| `rynit` | `22bf0ce1cbf07b52735c8bea1b5e3953d4c97e34d9d58d51b4bf41f9644d3d8c` |
| `rynctl` | `ba10504d30002729f07e077079905442d98570bb14f58d8345d59e6e5f612af5` |
| `rynlog` | `8b9336bea997797936569a6ee3d3ab6bbf2e39f3b11fadf97851eb6fb5f03e71` |
| `rynlogd` | `7a202e9600f7c640f8a8c4d688ef687e11d307dce26f40416745cb001d9c4ad9` |
| `rynalyze` | `34a6bb22658b9fbee16c648f02ebcd90e6d0cae46ba0348c5c5b76890e0bdd9e` |
| `systemctl` translator | `1f0f23d91f47d52e062e609851ecf4b18568750824eeed06385df0ab2d2093de` |
| `rynit-gaming` | `6279298d43787f4c38f0b5338344d7c13efacd8a0e41b424680dd7a08b67cfa3` |
| `rynit-migrate` | `29aad8c8efa427971ea36238af2b0c712263a809514a048e31332326a5f9bcfe` |
| setup serial trace (local only) | `a0b89af945ec871c089060da889962503cf6fcd7c73e84efd5e75d87034ee369` |
| test serial trace (local only) | `f0db395d9602c8c1bc8aa3b0773c25fc2abf8a6150e0278fd3e9ccfa58738dbf` |
| test JSON summary (local only) | `aa2a0da2f9f7c1f971b659cee97317b8c30a361f1160c7af7836838cd70e405a` |

The raw traces, JSON summaries, QCOW2 overlay, and release build directory
remain on Games2 and are not included in Git.
