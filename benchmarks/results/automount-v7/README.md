# Native automount on Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The `0.1.0-7` split packages passed the automount suite on the Ryzen 5 3600 KVM guest. Starting the automount armed the kernel trigger while the backing filesystem stayed inactive. Concurrent unprivileged readers activated it. The suite held the filesystem busy, waited for idle expiry after releasing it, and remounted it on the next access. It also exercised prompt failure with an unavailable source, a later successful retry, covered-trigger restart, recovery after an external unmount, and stopping a busy trigger. Shutdown completed without forcing and left zero managed mounts. Automount trace · Harness result

The mount, socket, timer and path, persistent logging, ordinary smoke and Dinit recovery suites used the same packaged image. The pilot exercised the initial implementation before the packaged run added external-unmount and busy-stop checks. Mount trace · Socket trace · Timer and path trace · Logging first boot · Logging second boot · Smoke trace · Dinit trace · Pilot trace

The original eight repeat runs alternated between one and four vCPUs. The harness rejected run 002 after a kernel message split the final mount count across two serial lines. Replaying all eight original traces with the corrected parser recovered the explicit zero count from that run and verified clean shutdown in every trace. Four additional boots with the corrected harness passed end to end. Original repeat results · Interleaved trace · Trace replay results · Final repeat results

The expanded configuration and graph fuzzer completed 250,000 executions with AddressSanitizer and seed 20261203 without a reported failure. It used the installed Rust 1.100 toolchain with bootstrap enabled for instrumentation and three initial inputs, including a paired automount graph. Fuzz output · Compiler flags · Toolchain

The stripped PID 1 binary measured 934,888 bytes, up 24,576 bytes from r6. The short-lived mount worker measured 386,072 installed bytes. An armed trigger with no backing mount holds descriptors in the manager and has no persistent worker. The smoke run sampled 2,972 KiB RSS and 1,641 KiB PSS in PID 1. Smoke memory reading

All 30 minimal console boots completed with the static scheduler, disposable overlays, VirtIO storage and an uncontrolled host cache on four vCPUs and 4 GiB of guest memory. Desktop and competitive workload measurements remain pending. Configuration · Summary · All samples · [Boot distribution](boot/distribution.svg)

| Metric | Median | P95 |
| --- | ---: | ---: |
| Manager initialization | 14 ms | 23 ms |
| Manager entry to default target readiness | 36 ms | 49 ms |
| QEMU launch to serial login prompt | 2,264 ms | 2,304 ms |

```sh
vm/lab.py --timeout 65 test automount --image vm/state/artix.automount.verified.qcow2
vm/lab.py --timeout 55 test mount --image vm/state/artix.automount.verified.qcow2
vm/lab.py --timeout 55 test socket --image vm/state/artix.automount.verified.qcow2
vm/lab.py --timeout 55 test activation --image vm/state/artix.automount.verified.qcow2
vm/lab.py --timeout 60 test logging --image vm/state/artix.automount.verified.qcow2
vm/lab.py --timeout 60 test smoke --image vm/state/artix.automount.verified.qcow2
vm/lab.py --timeout 60 test dinit --image vm/state/artix.automount.verified.qcow2
benchmarks/boot.py --image vm/state/artix.automount.verified.qcow2 --runs 30
```
