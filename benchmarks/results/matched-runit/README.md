# Matched Rynit and runit measurements on Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Both variants boot the same Artix Linux `7.3.6-artix1-1` kernel and initramfs on
four host-passthrough vCPUs, 4 GiB RAM and disposable VirtIO storage. The
comparison uses Rynit `0.1.0-19` and the Artix runit `2.3.1-2` package. Guest
setup verifies the signed package and extracts runit's namespaced tools and
control symlinks so Dinit's power commands and GRUB entry remain available.
Package verification trace · [Artix package repository](https://pkgpool.artixlinux.org/repos/system/os/x86_64/)

Runit runs as PID 1 and follows its standard three-stage lifecycle. Stage 1
selects a preinstalled service directory by symlink and creates volatile
supervisor state. Stage 2 starts the independent mount, hostname and loopback
commands, then runs `runsvdir`. Runit runs each long-lived service beneath
`runsv`. A bounded inotify-based fixture adapter waits on prerequisite files.
Each worker publishes readiness after binding its Unix socket. Getty waits
for the same report and prerequisite checks as the other matched profiles.
Runit's startup result includes the stage scripts and readiness adapter.
[Workload generator](../../../vm/compare_fixture.py) · [runit stages](https://smarden.org/runit/runit.8) · [runsvdir operation](https://smarden.org/runit/runsvdir.8)

The shared guest clock starts just before handing off PID 1 and stops after
the last worker reply and supervisor ancestry check. Login time starts at
QEMU launch. Readiness-time supervisor memory counts PID 1 and visible
supervision binaries, including `runsvdir`, `runsv` and inotify waiter
processes for the runit adapter. It excludes worker processes, getty and
generic shell interpreters. Proportional set size (PSS) apportions shared
pages to each process.

The host requests native poweroff after readiness and serial login. Runit
receives `runit-init 0`, exits stage 2, and runs the fixture's stage 3.
Stage 3 uses `sv` to stop the workload and exit its supervisors, then syncs
and remounts the root filesystem read-only. Runit handles the final poweroff.
[runit-init interface](https://smarden.org/runit/runit-init.8) · [sv interface](https://smarden.org/runit/sv.8)

The initial passing pilot populated the scan directory at boot, which triggered
`runsvdir`'s delay for a freshly modified directory. The final fixture follows
the Artix pattern of symlinking to an existing scan directory. The pilots
measured 1,018.52 ms with the boot-time copy and 31.13 ms with the preinstalled
runlevel for runit. Each pilot is a single observation. Initial pilot · Revised pilot

Host file caches and background activity are uncontrolled. The measurements
cover the console workload. Desktop boot, cold-cache behavior, sustained
contention and physical GPU performance require separate workloads.

## Results

All 30 pairs completed with alternating boot order. All attempts · Full statistics · [Paired plot](boot-and-poweroff/distribution.svg) · Image and test configuration

| Metric | Rynit median | runit median | Median paired difference (Rynit − runit) |
| --- | ---: | ---: | ---: |
| Manager entry to service readiness | 31.99 ms | 30.81 ms | +1.54 ms |
| QEMU launch to serial login | 2,277.12 ms | 2,277.47 ms | −0.62 ms |
| PID 1 RSS | 2,938 KiB | 656 KiB | +2,284 KiB |
| PID 1 PSS | 1,511 KiB | 652 KiB | +861 KiB |
| Aggregate supervisor PSS | 1,511 KiB | 2,339.5 KiB | −829 KiB |
| Supervisor and readiness adapter processes | 1 | 8 | −7 |
| Native poweroff request to kernel marker | 16.83 ms | 1,868.56 ms | −1,851.49 ms |

The paired service-readiness median was 1.54 ms lower for runit. The 95%
median rank interval for Rynit minus runit was −0.96 to +5.20 ms, so this
series leaves the boot-time difference uncertain. Serial login medians were
within 1 ms. Runit's PID 1 used less memory, and Rynit used less aggregate
supervisor PSS. The poweroff result includes runit's stage transition and its
`sv` stop and exit checks. Both variants reported a read-only root before
poweroff in every pair. The separate Dinit check reached recovery login on
the same image. Dinit recovery trace · [runit 2.3.1 source archive](https://smarden.org/runit/runit-2.3.1.tar.gz)

## Reproduce

Choose a fresh output path for the linked guest image.

```sh
vm/lab.py --timeout 90 deploy --refresh-fixtures --compare-guest --compare-runit --linked \
  --base vm/state/artix.gaming-r2.qcow2 \
  --output vm/state/artix.compare-runit-r2.qcow2
vm/lab.py test dinit --image vm/state/artix.compare-runit-r2.qcow2
python3 benchmarks/compare.py --against runit --pairs 30 --shutdown \
  --image vm/state/artix.compare-runit-r2.qcow2
python3 benchmarks/compare_plot.py SAMPLES.json distribution.svg
```

The boot-only fixture also reached readiness and serial login for both managers. Boot-only check
