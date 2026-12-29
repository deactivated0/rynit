# Timer and path activation on Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The Artix `0.1.0-4` packages passed the native PID 1 activation suite in the Ryzen 5 3600 KVM guest with four vCPUs, 4 GiB of RAM and VirtIO storage. The suite checked recurring timers, canceled timers, path watches that attach when missing directories appear, symlink rejection, and UTC calendar timer rearming after a guest clock change. The same image passed ordinary Rynit smoke, two-boot persistent logging recovery, and a Dinit recovery boot. Activation trace · Rynit smoke trace · Logging first boot · Logging second boot · Dinit trace

The direct-kernel console benchmark completed all 30 boots with the static scheduler. The runs used disposable overlays and an uncontrolled host page cache. These measurements describe the minimal guest workload. A P99 estimate would depend on the single slowest observation, so the report gives P95 and includes every observation. Configuration · Summary · All samples · [Boot distribution](boot/distribution.svg)

| Metric | Median | P95 |
| --- | ---: | ---: |
| Manager initialization | 12.5 ms | 18 ms |
| Manager entry to default target readiness | 32 ms | 43 ms |
| QEMU launch to serial login prompt | 2,245 ms | 2,328 ms |

With the manager's new unit fingerprint, the scheduling smoke test collected two training boots and one static/adaptive evaluation pair per pressure case. All 12 boots succeeded. One pair per case verifies retraining and policy selection. The larger r3 study remains the source for comparative scheduler estimates. r4 smoke summary · [r3 scheduler study](../scheduling-v3/README.md)

Commands issued from the repository root:

```sh
vm/lab.py --timeout 65 test activation --image vm/state/artix.activation.clean.qcow2
vm/lab.py --timeout 75 test logging --image vm/state/artix.activation.clean.qcow2
vm/lab.py --timeout 75 test smoke --image vm/state/artix.activation.clean.qcow2
vm/lab.py --timeout 65 test dinit --image vm/state/artix.activation.clean.qcow2
benchmarks/schedule.py --image vm/state/artix.activation.clean.qcow2 --training 2 --pairs 1
benchmarks/boot.py --image vm/state/artix.activation.clean.qcow2 --runs 30
```
