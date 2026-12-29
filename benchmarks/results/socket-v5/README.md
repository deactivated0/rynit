# Socket activation on Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The Artix `0.1.0-5` packages passed the native PID 1 suite in the Ryzen 5 3600 KVM guest with four vCPUs, 4 GiB of RAM, and VirtIO storage. The socket suite checked lazy startup, Unix stream and TCP connections, UDP datagrams, descriptor inheritance, a service running as UID 65534, an unprivileged control client, crash recovery, listener restart, and TCP port release after stopping the listener. The image also passed timer and path activation, ordinary smoke, two-boot logging recovery, and a Dinit GRUB recovery boot. Socket trace · Timer and path trace · Smoke trace · Logging first boot · Logging second boot · Dinit trace

The first socket suite timed out after confirming the three transport probes. The test driver had a hard dependency on the listener it stopped during the test, which caused the manager to stop the driver too. The verified image changes the test dependency to `Wants=` and retains the same Rynit packages. Pilot trace · Timeout record

The stripped PID 1 binary was 852,968 bytes in the updated Artix package, up 45,056 bytes from the previous package. The packaged smoke run recorded 2,888 KiB RSS and 1,557 KiB PSS for PID 1 across its workload. Memory reading

The benchmark completed all 30 boots of the minimal console target with the static scheduler, disposable overlays and an uncontrolled host page cache. Desktop and competitive workload measurements remain pending. Configuration · Summary · All samples · [Boot distribution](boot/distribution.svg)

| Metric | Median | P95 |
| --- | ---: | ---: |
| Manager initialization | 13 ms | 26 ms |
| Manager entry to default target readiness | 35.5 ms | 54 ms |
| QEMU launch to serial login prompt | 2,288 ms | 2,372 ms |

The new image also completed two scheduler-training boots and one static/adaptive evaluation pair in each of the three pressure cases. These 12 boots verify that both policies run with the revised graph. Comparative scheduler estimates come from the larger r3 study. r5 scheduling smoke · [r3 scheduler study](../scheduling-v3/README.md)

```sh
vm/lab.py --timeout 45 test socket --image vm/state/artix.socket.verified.qcow2
vm/lab.py --timeout 45 test activation --image vm/state/artix.socket.verified.qcow2
vm/lab.py --timeout 60 test logging --image vm/state/artix.socket.verified.qcow2
vm/lab.py --timeout 60 test smoke --image vm/state/artix.socket.verified.qcow2
vm/lab.py --timeout 60 test dinit --image vm/state/artix.socket.verified.qcow2
benchmarks/boot.py --image vm/state/artix.socket.verified.qcow2 --runs 30
benchmarks/schedule.py --image vm/state/artix.socket.verified.qcow2 --training 2 --pairs 1
```
