# Matched Rynit and OpenRC measurements on Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Both variants boot the same Artix image with Linux `7.3.6-artix1-1`, the
same initramfs, four host-passthrough vCPUs, 4 GiB RAM and disposable VirtIO
storage. The comparison uses packaged Rynit `0.1.0-19` and Artix OpenRC
`0.64.1-2`. Setup extracts the binaries, shared library, and service
runner files from the signed Artix package. Dinit keeps its package provider,
power commands, and GRUB recovery entry. Package verification trace · [Artix package repository](https://pkgpool.artixlinux.org/repos/system/os/x86_64/)

The shared bootstrap mounts the system filesystems before handing off PID 1.
OpenRC uses `openrc-init`, empty `sysinit` and `boot` runlevels, and a
parallel comparison runlevel. Both managers run the same mount, hostname,
loopback, serial getty, and three Unix-socket workers. Each worker signals
readiness through the manager's native notification channel after binding
its socket. The common report validates each worker's socket reply and
supervisor ancestry before getty starts. [Shared workload generator](../../../vm/compare_fixture.py) · [OpenRC's supervisor interface](https://raw.githubusercontent.com/OpenRC/openrc/0.64.1/sh/supervise-daemon.sh)

Manager-to-service readiness uses the common guest clock and excludes the
shared bootstrap. Login timing starts at QEMU launch and includes serial
transport. The memory snapshot counts PID 1 and the visible supervisor
binaries at readiness, including OpenRC's `supervise-daemon`, `openrc`
and `openrc-run` processes. It excludes the workers, getty, and generic shell
interpreters. PSS apportions shared pages across processes. These are
readiness-time snapshots.

The recorder requests native poweroff over a second serial port after
workload readiness and login. OpenRC enters its shutdown runlevel, runs a
filesystem sync and read-only remount, and applies the final termination
sequence in `openrc-init`. This version waits at least half a second before its
final kill signal. [OpenRC 0.64.1 shutdown code](https://raw.githubusercontent.com/OpenRC/openrc/0.64.1/src/openrc-init/openrc-init.c)

Host file caches and background activity are uncontrolled. The workload
covers a console boot. Desktop, cold-cache, storage-contention and physical GPU
results require separate runs.

## Results

All 30 pairs completed, alternating which manager booted first. All attempts · Full statistics · [Paired plot](boot-and-poweroff/distribution.svg) · Image and test configuration

| Metric | Rynit median | OpenRC median | Median paired difference (Rynit − OpenRC) |
| --- | ---: | ---: | ---: |
| Manager entry to service readiness | 30.65 ms | 154.11 ms | −122.59 ms |
| QEMU launch to serial login | 2,334.39 ms | 2,467.25 ms | −132.36 ms |
| PID 1 RSS | 2,942 KiB | 1,820 KiB | +1,120 KiB |
| PID 1 PSS | 1,515 KiB | 281 KiB | +1,232 KiB |
| Aggregate supervisor PSS | 1,515 KiB | 2,690.5 KiB | −1,176.5 KiB |
| Supervisor processes at readiness | 1 | 8 | −7 |
| Native poweroff request to kernel marker | 16.66 ms | 793.12 ms | −777.11 ms |

Rynit reached service readiness first in every pair. OpenRC's PID 1 consumed
less memory, and Rynit's aggregate supervisor PSS was lower. Both variants
reported a read-only root before powering off in every pair. In one Rynit
trace the kernel poweroff message interrupted the mount-count field. The
remainder appears as an unterminated `0` in the serial output and the JSON
leaves the count unset. The separate Dinit check booted the GRUB recovery
entry to its serial login. Interleaved trace · Dinit recovery

## Reproduce

Use an unused output path and pass it to the tests and benchmark.

```sh
vm/lab.py --timeout 90 deploy --refresh-fixtures --compare-guest --compare-openrc --linked \
  --base vm/state/artix.gaming-r2.qcow2 \
  --output vm/state/artix.compare-openrc-r5.qcow2
vm/lab.py test dinit --image vm/state/artix.compare-openrc-r5.qcow2
python3 benchmarks/compare.py --against openrc --pairs 30 --shutdown \
  --image vm/state/artix.compare-openrc-r5.qcow2
python3 benchmarks/compare_plot.py SAMPLES.json distribution.svg
```

The early pilots exposed three fixture errors. The worker initially expected an
environment variable that OpenRC did not pass through. Once the worker received
the descriptor choice as an argument, the report exposed a missing OpenRC
supervisor case in the ancestry check. The shutdown pilot then exposed a missing
`now` argument to `openrc-shutdown`. The initial traces are retained.
Initial pilots · Passing pilot

The boot-only fixture also reached service readiness and serial login for both managers. Boot-only check
