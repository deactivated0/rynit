# Matched Rynit and s6 measurements on Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The comparison boots the same Artix image with Linux `7.3.6-artix1-1`, the
same initramfs, four host-passthrough vCPUs, 4 GiB RAM and disposable VirtIO
storage. It compares packaged Rynit `0.1.0-19` with
`s6-linux-init 1.2.0.2-2`, `s6 2.15.1.1-1` and `s6-rc 0.8.0.2-2`. The
setup verifies the signed s6-linux-init package and extracts its namespaced
files so the Dinit power commands remain available. Package setup trace

Both managers start the same filesystem, hostname, loopback and serial getty
commands and the same three Unix-socket workers. The graph has two independent
workers and a third that depends on both. Each worker notifies its supervisor
after binding its socket. The common probe queries each worker and checks it
is supervised by the tested manager. Getty starts after the probe finishes.
s6 uses its offline-compiled s6-rc database and standard catch-all logger. No
early getty is enabled. [Workload generator](../../../vm/compare_fixture.py) · [s6 startup](https://skarnet.org/software/s6-linux-init/s6-linux-init.html) · [s6-rc compilation](https://skarnet.org/software/s6-rc/s6-rc-compile.html)

The common guest clock starts immediately before handing off PID 1 after the
same bootstrap and stops after checking the last worker. Login timing starts at
QEMU launch and includes the kernel, initramfs and serial transport. Memory is
sampled at workload readiness. Aggregate supervisor memory sums PID 1 plus
current supervisor executables, including s6's logger and control processes.
This snapshot can include short-lived manager processes still working on the
startup transaction. It excludes benchmark workers, getty and shell scripts.
RSS can count shared pages more than once. PSS attributes a share of those
pages to each process. This measures readiness-time memory rather than steady
idle memory.

A second serial port requests native poweroff after both readiness and the
login prompt. Each guest must report a read-only root. This exercises s6's
default three-second TERM-to-KILL grace period as well as its service and
filesystem shutdown. [s6 shutdown documentation](https://skarnet.org/software/s6-linux-init/s6-linux-init-shutdown.html)

Host file caches and background activity are uncontrolled. This console workload
does not exercise desktop startup, sustained contention, cold-cache boot or
gaming.

## Results

All 30 pairs completed with the corrected recorder. Boot order alternated
within the series. All attempts · Full statistics · [Paired plot](boot-and-poweroff/distribution.svg) · Image and test configuration

| Metric | Rynit median | s6 median | Median paired difference (Rynit − s6) |
| --- | ---: | ---: | ---: |
| Manager entry to service readiness | 30.07 ms | 53.59 ms | −23.34 ms |
| QEMU launch to serial login | 2,323.08 ms | 2,345.92 ms | −21.23 ms |
| PID 1 RSS | 2,938 KiB | 2,244 KiB | +692 KiB |
| PID 1 PSS | 1,511 KiB | 567 KiB | +940.5 KiB |
| Aggregate supervisor PSS | 1,511 KiB | 4,302 KiB | −2,797 KiB |
| Supervisor processes at readiness | 1 | 18 | −17 |
| Native poweroff request to kernel marker | 17.13 ms | 3,043.29 ms | −3,025.88 ms |

Rynit reached service readiness first in every pair. Its PID 1 used more
memory than s6-svscan alone, and its aggregate supervisor PSS was lower than
s6's stack. The shutdown measurement includes each manager's native path and
s6's default grace period. Both managers reported a read-only root across all
30 pairs. In one Rynit attempt, the mount-count field shared its line with
the kernel poweroff message. The remainder appears as an unterminated `0`
in the serial trace and the JSON leaves the count unset. Dinit recovery
reached the GRUB recovery entry's serial login on the comparison image.
Interleaved trace · Dinit recovery trace

## Reproduce

Use a fresh output path if the image already exists.

```sh
vm/lab.py --timeout 90 deploy --refresh-fixtures --compare-guest --compare-s6 --linked \
  --base vm/state/artix.gaming-r2.qcow2 \
  --output vm/state/artix.compare-s6-r1.qcow2
vm/lab.py test dinit --image vm/state/artix.compare-s6-r1.qcow2
python3 benchmarks/compare.py --against s6 --pairs 30 --shutdown \
  --image vm/state/artix.compare-s6-r1.qcow2
python3 benchmarks/compare_plot.py SAMPLES.json distribution.svg
```

Early deployment attempts exposed conflicts with the distro package's generic
power commands, a cache permission requirement for pacman's downloader,
and the Artix-specific skeleton path. The deployment shell also failed its
read-only remount after installing packages. For that step, the fixture used the
existing package-deployment sync and poweroff path. Both benchmark shutdown
paths independently verify a read-only root. Initial deployment traces · Passing pilot

The first 30-pair series yielded 29 complete pairs. In pair 9 the kernel
poweroff message appeared inside the Rynit shutdown record and the original
recorder missed it. The guest reached poweroff and the original attempt remains
recorded as a measurement failure. The recorder now recognizes a timestamped
kernel poweroff message at the end of a shared console line. Initial series · Affected serial trace
