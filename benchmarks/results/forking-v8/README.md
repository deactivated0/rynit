# Forking services on Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The `0.1.0-8` core packages passed the forking suite on the Ryzen 5 3600 KVM guest. A double-forking daemon ran as UID 65534, was adopted by PID 1, and released its readiness dependency. The checks covered daemon crash restart and sidecar cleanup, graceful TERM, cleanup on launcher timeout, and rejection of foreign, stale, symlinked and FIFO PID files. A separate fixture served a socket inherited across the launcher-to-daemon handoff. Forking suite trace · Initial pilot

The optional `rynit-migrate 0.1.0-2` package staged equivalent native definitions from Dinit `bgprocess` and systemd `Type=forking` inputs. The guest reloaded the graph without changing the already supervised daemon PID, then started the converted Dinit service and checked its adopted PID. Migration trace

The same image passed the automount, mount, socket, timer and path, persistent logging, ordinary smoke, and Dinit recovery suites. All privileged operations ran in disposable guest overlays. Automount trace · Mount trace · Socket trace · Timer and path trace · Logging first boot · Logging second boot · Smoke trace · Dinit trace

The configuration and graph fuzzer completed 300,000 executions with AddressSanitizer and seed 20261203 without a reported failure. Four initial inputs included a forking service with socket activation and a readiness dependency. The run used the installed Rust 1.100 toolchain with bootstrap enabled for instrumentation. Fuzz output · Compiler flags · Toolchain

The stripped PID 1 binary measured 951,272 bytes, up 16,384 bytes from r7. The smoke run measured 3,084 KiB RSS and 1,753 KiB PSS in PID 1. Smoke trace

All 30 minimal console boots completed with static scheduling, four vCPUs, 4 GiB of memory, disposable VirtIO overlays and an uncontrolled host cache. Desktop and competitive workload measurements remain pending. Configuration · Summary · All samples · [Boot distribution](boot/distribution.svg)

| Metric | Median | P95 |
| --- | ---: | ---: |
| Manager initialization | 17 ms | 23 ms |
| Manager entry to default target readiness | 38 ms | 103 ms |
| QEMU launch to serial login prompt | 2,726 ms | 3,004 ms |

```sh
vm/lab.py --timeout 65 test forking --image vm/state/artix.forking.verified.qcow2
vm/lab.py --timeout 60 test automount --image vm/state/artix.forking.verified.qcow2
vm/lab.py --timeout 55 test mount --image vm/state/artix.forking.verified.qcow2
vm/lab.py --timeout 55 test socket --image vm/state/artix.forking.verified.qcow2
vm/lab.py --timeout 55 test activation --image vm/state/artix.forking.verified.qcow2
vm/lab.py --timeout 60 test logging --image vm/state/artix.forking.verified.qcow2
vm/lab.py --timeout 60 test smoke --image vm/state/artix.forking.verified.qcow2
vm/lab.py --timeout 60 test dinit --image vm/state/artix.forking.verified.qcow2
benchmarks/boot.py --image vm/state/artix.forking.verified.qcow2 --runs 30
```
