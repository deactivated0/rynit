# Native mount units on Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The Artix `0.1.0-6` packages passed the mount suite on four KVM vCPUs and 4 GiB of memory. The guest formatted a fresh 64 MiB VirtIO scratch disk as ext4, wrote data, restarted the mount, and read the data back. The suite also verified read-only tmpfs, a hardened directory bind, mount dependencies inferred from source and target paths, stopping a dependent service before unmount, busy-filesystem recovery, reload protection for still-owned mounts, and rejection of symlink targets and foreign overmounts. Shutdown completed without forcing and reported zero remaining managed mounts. Mount trace · Mount harness summary

Socket activation, timer and path activation, persistent logging, the ordinary smoke suite, and the Dinit GRUB recovery boot all passed on the same image. During the first ordinary smoke boot, a kernel message split the shutdown marker on the serial console. The harness rejected the line. The corrected parser accepts the shutdown prefix and still requires a measured zero mount count for the mount suite. Socket trace · Timer and path trace · Logging first boot · Logging second boot · Smoke trace · Dinit trace · Original smoke capture

The stripped PID 1 binary was 910,312 bytes, up 57,344 bytes from the previous Artix package. The `rynit-mount` worker added 377,824 installed bytes and ran only during mount operations. The packaged smoke run measured 2,972 KiB RSS and 1,644 KiB PSS for PID 1. Memory reading

The expanded libFuzzer target completed 150,000 executions with AddressSanitizer and a fixed seed of 20261203 without a reported failure. Its three initial inputs include a nested mount graph and a graph with socket, timer and path activation. This was an unprivileged local run using the installed Rust 1.100 compiler with bootstrap enabled for sanitizer instrumentation. Toolchain · Compiler flags · Full fuzz output

The console benchmark completed all 30 attempts with the static scheduler, disposable overlays and an uncontrolled host page cache. The workload describes the minimal console path. Configuration · Summary · All samples · [Boot distribution](boot/distribution.svg)

| Metric | Median | P95 |
| --- | ---: | ---: |
| Manager initialization | 14 ms | 23 ms |
| Manager entry to default target readiness | 33 ms | 52 ms |
| QEMU launch to serial login prompt | 2,256 ms | 2,583 ms |

```sh
vm/lab.py --timeout 55 test mount --image vm/state/artix.mount.verified.qcow2
vm/lab.py --timeout 55 test socket --image vm/state/artix.mount.verified.qcow2
vm/lab.py --timeout 55 test activation --image vm/state/artix.mount.verified.qcow2
vm/lab.py --timeout 60 test logging --image vm/state/artix.mount.verified.qcow2
vm/lab.py --timeout 60 test smoke --image vm/state/artix.mount.verified.qcow2
vm/lab.py --timeout 60 test dinit --image vm/state/artix.mount.verified.qcow2
benchmarks/boot.py --image vm/state/artix.mount.verified.qcow2 --runs 30
```
