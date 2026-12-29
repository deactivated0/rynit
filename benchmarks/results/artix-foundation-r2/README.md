# Artix device and system bus profile on KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The `rynit-artix 0.1.0-2` package passed the VM profile suite. The test queried the system message bus after its readiness notification and again after a supervised restart with a new main PID. Udev created the persistent path for a scratch VirtIO disk, removed the path when the guest removed the device, and restored it on PCI rescan. Shutdown reached a read-only root without forcing services down. The separate Dinit GRUB entry reached its recovery marker and serial login. Profile test · Dinit recovery · Package build

The first package attempt used an unsupported task-limit directive. After correcting that definition, a guest run identified a race between launching udev and contacting its control socket. The revised readiness bridge waits for `READY=1` with the supervised daemon's kernel credentials before allowing coldplug to begin. Package validation failure · Startup race trace

The direct-boot series required both `artix-foundation.target` and the serial login prompt. The target includes the local console, D-Bus readiness and completion of udev's initial event batches. Both series used four vCPUs, 4 GiB RAM, static scheduling, direct-kernel KVM boot and a fixed linked QCOW2 image. The host cache and host activity were uncontrolled. The guest root ran ext4 journal recovery on these images before entering PID 1. First configuration · Second configuration

| Run | Completed | Manager to target median | Manager to target P95 | QEMU launch to serial login median |
| --- | ---: | ---: | ---: | ---: |
| First | 29/30 | 418 ms | 911 ms | 2,443 ms |
| After serial parser fix | 30/30 | 751 ms | 1,731 ms | 2,975 ms |

Attempt 13 of the first run timed out in the recorder. Its serial log contains both readiness events in one line because the login prompt had no terminating newline. The first run preserves the recorded timeout. The corrected parser was applied to a separate complete series. The spread across both runs limits timing comparisons. Timed-out attempt · First run samples · Second run samples · [Second run distribution](boot/distribution.svg)

```sh
vm/lab.py --timeout 65 test artix --image vm/state/artix.foundation.r2.qcow2
vm/lab.py --timeout 60 test dinit --image vm/state/artix.foundation.r2.qcow2
benchmarks/boot.py --runs 30 --target artix-foundation.target --image vm/state/artix.foundation.r2.qcow2
benchmarks/plot.py SAMPLES.json distribution.svg --target artix-foundation.target
```
