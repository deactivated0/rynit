# Linux init console scope status

Status recorded on 2026-12-27. This is a functional report, not a performance comparison.

## Performance status

No performance samples were collected for this scope. The account running the lab cannot read or write `/dev/kvm`, which is mode `0660` and owned by `root:root`. The benchmark runner therefore used QEMU TCG only for functional checks. TCG timings are not performance evidence. There are no 30-boot samples, medians, P95 values, confidence intervals, or speed claims in this report.

QEMU 11.1.3 is available in the Games2-local bundle at `vm/state/vendor/usr/bin/qemu-system-x86_64`; it was not on the shell's default `PATH`. The execution environment reported Linux From Scratch x86_64, kernel `7.4.0-lfs-x86_64`, and an AMD Ryzen 5 3600. No host permissions or configuration were changed.

## Functional-only console matrix

The six initial fixtures each booted once in randomized order under TCG. A separate BusyBox follow-up used the same 4 vCPUs, 4096 MiB RAM, Q35, CPU model `max`, VirtIO QCOW2 snapshot with `cache=none`, serial `ttyS0`, no display or audio device, and the same fixed 45-second functional timeout. TCG timestamps are not retained as performance evidence.

| Init system | Pinned package version in fixture | Guest root | Guest kernel | TCG functional result | Performance result |
|---|---|---|---|---|---|
| Rynit | `0.1.0-37` | Artix Linux | `7.3.8-artix1-1` | Workload marker and serial login verified | Blocked; current Rynit 1.0.0 unmeasured |
| Dinit | `0.23.0-1` | Artix Linux | `7.3.7-artix1-1` | Workload marker and serial login verified | Blocked |
| OpenRC | `0.64.1-2` | Artix Linux | `7.3.6-artix1-1` | Workload marker and serial login verified | Blocked |
| runit | `2.3.1-2` | Artix Linux | `7.3.6-artix1-1` | Workload marker and serial login verified | Blocked |
| s6/s6-rc | `s6 2.15.1.1-1`; `s6-rc 0.8.0.2-2`; `s6-linux-init 1.2.0.2-2` | Artix Linux | `7.3.7-artix1-1` | Workload marker and serial login verified | Blocked |
| systemd | `262.2-1` | Arch Linux | `7.3.6-artix1-1` | Workload marker and serial login verified | Blocked; kept separate from Artix results |
| SysVinit | Not pinned | No fixture | Not available | Not run | Unintegrated; absent from the refreshed Artix and Arch package databases checked |
| BusyBox init | `1.36.1-4` | Arch Linux | `7.3.6-artix1-1` | PID 1 marker, workload-ready marker, and serial login verified | Blocked; TCG functional check only |
| GNU Shepherd | Not pinned | No fixture | Not available | Not run | Unintegrated; absent from the refreshed Artix package database checked |
| Finit | Not pinned | No fixture | Not available | Not run | Unintegrated; absent from the refreshed Artix package database checked |

The six initial package versions come from their guest deployment records. The checked-in [configuration](configuration.json) pins those images, kernels, and initramfs files by SHA-256. The separate [BusyBox configuration](busybox-configuration.json) records its pinned package, image backing chain, kernel, VM settings, and adapter differences; [busybox-functional.json](busybox-functional.json) contains the marker results. The six initial raw serial traces remain on Games2 under `benchmarks/runs/console-functional-20261227T151856Z-bba338fc/`; [raw.SHA256SUMS](raw.SHA256SUMS) lists their digests. BusyBox failed and passing traces are recorded in [busybox-functional.SHA256SUMS](busybox-functional.SHA256SUMS), and package/preparation traces in [busybox-preparation.SHA256SUMS](busybox-preparation.SHA256SUMS). Raw serial traces are omitted from Git under the benchmark repository's existing artifact policy.

The six initial fixtures use separate roots and multiple kernel versions. The systemd fixture uses Arch Linux because systemd is not an Artix init choice. The BusyBox fixture is an Arch overlay cloned from that systemd root and uses the same kernel artifact. Its inittab adapter supplies dependency and readiness behavior with shell scripts and FIFOs because BusyBox init has no native dependency graph or notification protocol. These functional boots do not form an equivalent timing set and must not be ranked against one another. The Rynit fixture contains `0.1.0-37`, not the current 1.0.0 package.

The six initial fixtures have no separate serial PID 1-ready marker; they report manager entry and workload readiness together, followed by serial login. BusyBox emits a distinct PID 1 marker, then a service-ready marker, then the login prompt. The BusyBox functional run discards all timestamps. A future KVM runner still needs separately retained PID 1, essential-service, and login times for every system.

## Package discovery for remaining systems

The package discovery probes ran as disposable TCG guests and are not benchmark samples. After `pacman -Sy --noconfirm`, the Artix `system`, `galaxy`, and `world` databases had no package named `sysvinit`, `busybox`, `shepherd`, or `finit`. The refreshed Arch `core` and `extra` databases had no `sysvinit` package, but offered BusyBox `1.36.1-4` from `extra`; that package was later installed and booted in the separate BusyBox fixture.

## BusyBox TCG functional follow-up

A shell-based native inittab adapter avoided the helper build and installed Arch BusyBox `1.36.1-4` inside a disposable Arch guest. The accepted fixture was booted once under TCG with the fixed 45-second functional timeout. The trace verifies `RYNIT_BUSYBOX_PID1_READY`, `RYNIT_BUSYBOX_READY workers=a,b,c getty=started`, and the serial login prompt. No timing values were retained.

The BusyBox workload uses one sequential inittab `sysinit` action for `mount -a`, the BusyBox hostname applet, and loopback setup. BusyBox `respawn` actions run workers `a`, `b`, and `c`; blocking FIFOs provide the `a`/`b` dependency edges and service-ready notifications. A FIFO watcher waits for those workers and getty before writing the ready marker. This adapter changes the manager implementation while retaining the same essential actions and readiness condition.

The first source-helper preparation stalled fetching `cc` from crates.io. The first shell-adapter install attempt lacked guest DNS; the next synchronized package databases and downloaded BusyBox but failed signature verification because the Arch keyring was uninitialized. A third attempt initialized and populated the Arch keyring, installed the pinned package, and verified its `init` applet. The first functional boot found a missing hostname command and readiness workers that exited. The accepted refresh used the BusyBox hostname applet and persistent FIFO readers. A separate probe of the earlier interrupted partial disk reached Bash only at its 45-second limit while recovering the ext4 journal; it is not a benchmark sample. The provisioning and failed functional traces, with reasons, remain on Games2 and their digests are recorded in the manifests above.

`vm/compare_fixture.py` has native service adapters for Rynit, Dinit, OpenRC, runit, s6, systemd, and BusyBox init. `vm/lab.py prepare-busybox` provisions the Arch BusyBox fixture. `vm/guest-compare-init.sh` dispatches the other six managers. SysVinit has no package in either queried database and no separate SysVinit guest. GNU Shepherd and Finit have no Artix packages in the refreshed database; no Guix or source-built Finit guest was prepared. These three systems remain unintegrated and unmeasured.

## Discarded functional attempts

- The first wrapper pass used one Artix image for every manager and waited for the readiness record on a second serial port. The fixture emitted it on `ttyS0`; those wrapper results were discarded. OpenRC, runit, and s6 also emitted `RYNIT_COMPARE_TEST_FAILED No such file or directory (os error 2)` because that shared image lacked their manager-specific files. The accepted pass used the matching image per system and parsed the primary serial stream.
- A Rynit interactive check against `artix.rynit.qcow2` stopped at `rynit: boot target interactive-lab.target is missing` and reached the fixed 45-second timeout. That image did not contain the requested test target. The accepted Rynit check used the matched console fixture.

Neither discarded attempt contributes a performance sample.

## Reproduce the functional-only check

Run from the repository root with the Games2 VM state mounted. This command forces TCG and does not calculate or retain performance statistics:

```sh
RYNIT_LAB_STATE=/mnt/Games2/rynit/vm/state \
RYNIT_LAB_ACCEL=tcg \
python3 benchmarks/console_functional.py \
  --image rynit=/mnt/Games2/rynit/vm/state/artix.compare-r75.qcow2 \
  --image dinit=/mnt/Games2/rynit/vm/state/artix.compare-dinit-r31.qcow2 \
  --image openrc=/mnt/Games2/rynit/vm/state/artix.compare-openrc-r5.qcow2 \
  --image runit=/mnt/Games2/rynit/vm/state/artix.compare-runit-r2.qcow2 \
  --image s6=/mnt/Games2/rynit/vm/state/artix.compare-s6-r31.qcow2 \
  --image systemd=/mnt/Games2/rynit/vm/state/arch.compare-systemd-r3.qcow2 \
  --init-version rynit=0.1.0-37 \
  --init-version dinit=0.23.0-1 \
  --init-version openrc=0.64.1-2 \
  --init-version runit=2.3.1-2 \
  --init-version 's6=s6 2.15.1.1-1; s6-rc 0.8.0.2-2; s6-linux-init 1.2.0.2-2; execline 2.10.0.0-1' \
  --init-version systemd=262.2-1
```

The benchmark reports for older KVM runs remain separate historical artifacts. They do not replace the blocked current-version performance matrix above.

Run the BusyBox check separately against its pinned Arch overlay:

```sh
RYNIT_LAB_STATE=/mnt/Games2/rynit/vm/state \
RYNIT_LAB_ACCEL=tcg \
python3 benchmarks/console_functional.py \
  --systems busybox \
  --image busybox=/mnt/Games2/rynit/vm/state/arch.compare-busybox-r4.qcow2 \
  --init-version busybox=1.36.1-4
```
