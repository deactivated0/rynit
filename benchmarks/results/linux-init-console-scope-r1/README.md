# Linux init console scope status

Status recorded on 2026-12-27. This is a functional report, not a performance comparison.

## Performance status

No performance samples were collected for this scope. The account running the lab cannot read or write `/dev/kvm`, which is mode `0660` and owned by `root:root`. The benchmark runner therefore used QEMU TCG only for functional checks. TCG timings are not performance evidence. There are no 30-boot samples, medians, P95 values, confidence intervals, or speed claims in this report.

QEMU 11.1.3 is available in the Games2-local bundle at `vm/state/vendor/usr/bin/qemu-system-x86_64`; it was not on the shell's default `PATH`. The execution environment reported Linux From Scratch x86_64, kernel `7.4.0-lfs-x86_64`, and an AMD Ryzen 5 3600. No host permissions or configuration were changed.

## Functional-only console matrix

The six existing fixtures each booted once in randomized order under TCG. Every run used 4 vCPUs, 4096 MiB RAM, Q35, CPU model `max`, a disposable VirtIO QCOW2 snapshot with `cache=none`, serial `ttyS0`, and a fixed 45-second timeout. The VM had no display or audio device. The shared workload includes filesystem mounts, hostname setup, loopback setup, three supervised Unix-socket workers, and a serial getty. The final marker verifies the required workers and getty before the prompt check.

| Init system | Pinned package version in fixture | Guest root | Guest kernel | TCG functional result | Performance result |
|---|---|---|---|---|---|
| Rynit | `0.1.0-37` | Artix Linux | `7.3.8-artix1-1` | Workload marker and serial login verified | Blocked; current Rynit 1.0.0 unmeasured |
| Dinit | `0.23.0-1` | Artix Linux | `7.3.7-artix1-1` | Workload marker and serial login verified | Blocked |
| OpenRC | `0.64.1-2` | Artix Linux | `7.3.6-artix1-1` | Workload marker and serial login verified | Blocked |
| runit | `2.3.1-2` | Artix Linux | `7.3.6-artix1-1` | Workload marker and serial login verified | Blocked |
| s6/s6-rc | `s6 2.15.1.1-1`; `s6-rc 0.8.0.2-2`; `s6-linux-init 1.2.0.2-2` | Artix Linux | `7.3.7-artix1-1` | Workload marker and serial login verified | Blocked |
| systemd | `262.2-1` | Arch Linux | `7.3.6-artix1-1` | Workload marker and serial login verified | Blocked; kept separate from Artix results |
| SysVinit | Not pinned | No fixture | Not available | Not run | Unintegrated; absent from the refreshed Artix and Arch package databases checked |
| BusyBox init | Arch `busybox` `1.36.1-4` is available | No completed fixture | Not available | Not run | Unintegrated; fixture preparation stopped at the helper build when Cargo could not fetch locked crate `cc` |
| GNU Shepherd | Not pinned | No fixture | Not available | Not run | Unintegrated; absent from the refreshed Artix package database checked |
| Finit | Not pinned | No fixture | Not available | Not run | Unintegrated; absent from the refreshed Artix package database checked |

The package versions above come from the corresponding guest deployment or provisioning serial records. The checked-in [configuration](configuration.json) pins each image, kernel, and initramfs by SHA-256 and records the VM settings and randomized order. The [functional summary](functional.json) contains only pass/fail markers. The six raw serial traces remain on Games2 under `benchmarks/runs/console-functional-20261227T151856Z-bba338fc/`; [raw.SHA256SUMS](raw.SHA256SUMS) lists their digests. Raw serial traces are omitted from Git under the benchmark repository's existing artifact policy.

These images use different kernels and separate roots. The systemd fixture uses Arch Linux because systemd is not an Artix init choice. The other fixtures use Artix. These functional boots do not form an equivalent timing set and must not be ranked against one another. The Rynit fixture contains `0.1.0-37`, not the current 1.0.0 package.

The shared fixture has no separate PID 1-ready timestamp. It records the manager-entry and workload-ready fields in one marker, followed by a serial login marker. A future KVM run needs an explicit PID 1 readiness marker before it can report all three requested stages separately.

## Package availability and unintegrated systems

The package discovery probes ran as disposable TCG guests and are not benchmark samples. After `pacman -Sy --noconfirm`, the Artix `system`, `galaxy`, and `world` databases had no package named `sysvinit`, `busybox`, `shepherd`, or `finit`. The refreshed Arch `core` and `extra` databases had no `sysvinit` package, but offered `busybox` `1.36.1-4` from `extra`.

## BusyBox fixture preparation blocker

A disposable TCG preparation attempt started an Arch root for the BusyBox package, but stopped before installing BusyBox or booting that init. The helper command `cargo build --locked --release -p rynit --example compare-boot` failed fetching locked crate `cc` for `libmimalloc-sys`: crates.io transferred no data for 30 seconds across three retries. A host-linker fallback could not find system libraries; the offline Cargo cache did not contain the complete locked source set (`windows-link 0.2.1` was unavailable). No BusyBox boot or timing is claimed. The provisioning serial log digest is in [busybox-preparation.SHA256SUMS](busybox-preparation.SHA256SUMS).

Image hashes, exact guest commands, query limits, and package probe log paths are recorded in [configuration.json](configuration.json); the six console functional traces are listed in [raw.SHA256SUMS](raw.SHA256SUMS), and the two package-probe trace digests are in [package-probes.SHA256SUMS](package-probes.SHA256SUMS). All raw serial logs remain on Games2.

The first Arch package probe stopped before querying because that minimal guest did not contain `dhcpcd`. A second reached pacman but found no configured mirror. The final probe configured the official Arch geo mirror, refreshed databases, and retrieved both package results; its trailing shutdown command used an Artix-only BusyBox path and failed after the query marker. That cleanup failure does not change the package query result and is not a boot test.

`vm/compare_fixture.py` has native service adapters only for Rynit, Dinit, OpenRC, runit, s6, and systemd. `vm/guest-compare-init.sh` dispatches only those six managers. SysVinit has no available package in either queried database and no separate SysVinit guest. BusyBox init has a discoverable Arch package but its fixture preparation failed before install. GNU Shepherd and Finit have no Artix packages in the refreshed database; no Guix or source-built Finit guest was prepared. None of these four systems has a pinned installed version or verified boot behavior.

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
