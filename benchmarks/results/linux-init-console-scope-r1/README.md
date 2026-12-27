# Linux init console scope status

Status recorded on 2026-12-27. This is a functional report, not a performance comparison.

## Performance status

No performance samples were collected for this scope. The account running the lab cannot read or write `/dev/kvm`, which is mode `0660` and owned by `root:root`. The benchmark runner therefore used QEMU TCG only for functional checks. TCG timings are not performance evidence. KVM benchmark boots started: 0; target: 30 per system; valid samples: 0/30 each. For each of the three milestones, `n=0`; mean, minimum, maximum, median, P95, P99, standard deviation, and 95% confidence interval are unavailable, not zero milliseconds. There are no speed claims in this report. The same counts and null timing values are recorded in [performance-summary.json](performance-summary.json).

QEMU 11.1.3 is available in the Games2-local bundle at `vm/state/vendor/usr/bin/qemu-system-x86_64`; it was not on the shell's default `PATH`. The execution environment reported Linux From Scratch x86_64, kernel `7.4.0-lfs-x86_64`, and an AMD Ryzen 5 3600. No host permissions or configuration were changed.

## Historical matched KVM timings

The current scope above has no timing samples. To give numeric context without treating TCG as a speed test, this section summarizes five older, matched KVM comparisons against Rynit `0.1.0-61`. Each experiment completed 30 paired boots and used its own common service workload. These results are not measurements of current Rynit `1.0.0`, and different rows are separate runs; do not combine them into a cross-system ranking. The historical reports and their setup notes are linked below. Their raw per-boot samples are not present in this checkout.

“Manager to ready” measures manager exec to the shared essential-workload-ready marker. “Serial login” measures QEMU launch to the serial TTY login prompt. Neither is a PID 1-ready measurement or a kernel-to-login full-boot metric. Values are milliseconds. The paired interval is a 95% median-rank interval for Rynit minus the target; negative values mean the Rynit observation was lower in that paired series.

| Target and pinned version | Paired boots | Workload-ready median, Rynit / target | Paired median difference (95% median-rank interval) | Serial-login median, Rynit / target | Paired median difference (95% median-rank interval) | Report |
|---|---:|---:|---:|---:|---:|---|
| Dinit `0.23.0-1` | 30 | 24.157 / 76.828 | −46.983 (−67.182 to −32.190) | 2,979.413 / 3,214.657 | −213.004 (−435.733 to +18.100) | [details](../matched-dinit-r61/README.md) |
| OpenRC `0.64.4-1` (`libeinfo 0.64.4-1`) | 30 | 753.432 / 1,601.481 | −727.291 (−1,002.961 to −327.566) | 5,131.065 / 6,172.398 | −896.453 (−1,594.333 to −401.113) | [details](../matched-openrc-r61/README.md) |
| runit `2.3.1-2` | 30 | 246.210 / 271.288 | −10.411 (−57.246 to +72.786) | 4,025.722 / 3,921.688 | −37.473 (−116.795 to +86.071) | [details](../matched-runit-r61/README.md) |
| s6 `2.15.1.1-1`, s6-rc `0.8.0.2-2`, execline `2.10.0.0-1`, skalibs `2.16.0.0-1`, s6-linux-init `1.2.0.2-2` | 30 | 22.560 / 48.719 | −27.338 (−31.620 to −20.767) | 2,620.668 / 2,693.200 | −39.035 (−111.514 to +19.146) | [details](../matched-s6-r61/README.md) |
| systemd `262.2-1` | 30 | 9.649 / 222.992 | −213.198 (−216.529 to −206.725) | 2,480.451 / 2,688.393 | −212.234 (−237.162 to −183.829) | [details](../matched-systemd-r61/README.md) |

The reports publish these additional per-manager distribution statistics (mean; minimum–maximum; sample standard deviation; P95). P99 was omitted by the original reports. The s6 report published medians and paired intervals only, so its other statistics are unavailable here.

| Target | Metric | Rynit mean; min–max; SD; P95 | Target mean; min–max; SD; P95 |
|---|---|---|---|
| Dinit | Workload ready | 46.745; 15.831–229.751; 50.295; 167.806 | 100.217; 22.879–357.823; 72.431; 300.861 |
| Dinit | Serial login | 3,061.106; 2,630.501–3,732.660; 288.532; 3,651.644 | 3,243.887; 2,788.359–3,894.283; 330.455; 3,841.172 |
| OpenRC | Workload ready | 787.052; 168.455–1,492.168; 353.878; 1,393.788 | 1,590.856; 513.288–2,927.703; 605.688; 2,651.443 |
| OpenRC | Serial login | 5,248.502; 3,544.749–6,576.942; 749.425; 6,423.209 | 6,210.925; 4,191.003–7,995.312; 838.261; 7,698.463 |
| runit | Workload ready | 348.410; 22.987–1,251.137; 290.625; 826.898 | 364.873; 32.644–1,127.326; 270.279; 774.578 |
| runit | Serial login | 3,866.869; 2,538.574–5,993.540; 914.967; 5,322.901 | 3,828.211; 2,583.798–5,807.208; 879.766; 5,092.658 |
| s6/s6-rc | Workload ready and serial login | Not included in archived report summary | Not included in archived report summary |
| systemd | Workload ready | 10.563; 7.914–19.531; 2.919; 17.694 | 224.729; 210.845–246.879; 9.160; 240.744 |
| systemd | Serial login | 2,488.310; 2,447.212–2,574.246; 31.608; 2,548.960 | 2,736.404; 2,633.995–3,424.082; 155.981; 3,074.562 |

The systemd comparison used an Arch root with the same Artix kernel and initramfs for both managers; it is a separate distro context from the Artix rows. The old Rynit-to-target readiness intervals for Dinit login, s6 login, and runit readiness/login include zero and do not establish a timing winner for those metrics. SysVinit, BusyBox init, GNU Shepherd, and Finit have no matched KVM timing result in this scope.

Historical median ratios (Rynit `0.1.0-61` relative to the listed target; negative means the Rynit median was lower) are: Dinit, workload ready −68.56% and serial login −7.32%; OpenRC, −52.95% and −16.87%; runit, −9.24% and +2.65%; s6/s6-rc, −53.69% and −2.69%; systemd, −95.67% and −7.73%. These are calculated from the two reported sample medians, not medians of paired percentage changes. They are separate 30-boot historical experiments, not a single ranking. The paired difference intervals above include zero for Dinit login, runit readiness and login, and s6 login; those rows do not show a resolved paired timing advantage.

The machine-readable copy of these published summaries is [historical-paired-context.json](historical-paired-context.json). It records the missing raw-sample status instead of presenting the summarized values as raw data.

## Functional-only console matrix

The six initial fixtures each booted once in randomized order under TCG. A separate BusyBox follow-up used the same 4 vCPUs, 4096 MiB RAM, Q35, CPU model `max`, VirtIO QCOW2 snapshot with `cache=none`, serial `ttyS0`, no display or audio device, and the same fixed 45-second functional timeout. TCG timestamps are not retained as performance evidence.

No performance timings exist for these runs. Each system has 0 of 30 requested valid KVM boots, or 0 of 300 overall. The three milestone sample counts are PID 1 readiness, essential-service readiness, and serial TTY login; each has `n=0`, so minimum, maximum, mean, median, P95, P99, sample standard deviation, and 95% confidence intervals are unavailable. “Unavailable” does not mean zero milliseconds; TCG timing is excluded.

| Init system | Pinned version | Guest root and kernel | TCG functional result | Valid KVM boots | PID 1 / services / login n | Mean / min / max / median / P95 / P99 / SD / 95% CI (ms) |
|---|---|---|---|---:|---:|---|
| Rynit | `0.1.0-37` | Artix, `7.3.8-artix1-1` | Workload marker and serial login verified | 0/30 | 0 / 0 / 0 | unavailable |
| Dinit | `0.23.0-1` | Artix, `7.3.7-artix1-1` | Workload marker and serial login verified | 0/30 | 0 / 0 / 0 | unavailable |
| OpenRC | `0.64.1-2` | Artix, `7.3.6-artix1-1` | Workload marker and serial login verified | 0/30 | 0 / 0 / 0 | unavailable |
| runit | `2.3.1-2` | Artix, `7.3.6-artix1-1` | Workload marker and serial login verified | 0/30 | 0 / 0 / 0 | unavailable |
| s6/s6-rc | `s6 2.15.1.1-1`; `s6-rc 0.8.0.2-2`; `s6-linux-init 1.2.0.2-2` | Artix, `7.3.7-artix1-1` | Workload marker and serial login verified | 0/30 | 0 / 0 / 0 | unavailable |
| systemd | `262.2-1` | Arch, `7.3.6-artix1-1` | Workload marker and serial login verified | 0/30 | 0 / 0 / 0 | unavailable; kept separate from Artix results |
| SysVinit | `3.18` source archive; guest install failed | Arch, `7.3.6-artix1-1` | Not booted; expected init executable missing after build | 0/30 | 0 / 0 / 0 | unavailable; blocked before boot |
| BusyBox init | `1.36.1-4` | Arch, `7.3.6-artix1-1` | PID 1, workload-ready, and serial login verified | 0/30 | 0 / 0 / 0 | unavailable; TCG functional check only |
| GNU Shepherd | `1.0.9` source; Fibers `1.1.0` | Arch build overlay from `arch.compare-systemd-r3`; kernel `7.3.6-artix1-1` | Build blocked before boot | 0/30 | 0 / 0 / 0 | unavailable; blocked before boot |
| Finit | Not pinned | No fixture | Not run | 0/30 | 0 / 0 / 0 | unavailable; not integrated |

Each of the three `n` values is a separate valid KVM sample count for PID 1 readiness, essential-service readiness, and serial TTY login. Because each is zero, medians, P95 values, and 95% confidence intervals cannot be computed. These null values do not represent zero milliseconds.

The six initial package versions come from their guest deployment records. The checked-in [configuration](configuration.json) pins those images, kernels, and initramfs files by SHA-256. The separate [BusyBox configuration](busybox-configuration.json) records its pinned package, image backing chain, kernel, VM settings, and adapter differences; [busybox-functional.json](busybox-functional.json) contains the marker results. The six initial raw serial traces remain on Games2 under `benchmarks/runs/console-functional-20261227T151856Z-bba338fc/`; [raw.SHA256SUMS](raw.SHA256SUMS) lists their digests. BusyBox failed and passing traces are recorded in [busybox-functional.SHA256SUMS](busybox-functional.SHA256SUMS), and package/preparation traces in [busybox-preparation.SHA256SUMS](busybox-preparation.SHA256SUMS). SysVinit source-build and compiler diagnostics are recorded in [sysvinit-preparation.SHA256SUMS](sysvinit-preparation.SHA256SUMS). GNU Shepherd source-build and compiler diagnostics are recorded in [shepherd-preparation.SHA256SUMS](shepherd-preparation.SHA256SUMS). Raw serial traces are omitted from Git under the benchmark repository's existing artifact policy.

The six initial fixtures use separate roots and multiple kernel versions. The systemd fixture uses Arch Linux because systemd is not an Artix init choice. The BusyBox fixture is an Arch overlay cloned from that systemd root and uses the same kernel artifact. Its inittab adapter supplies dependency and readiness behavior with shell scripts and FIFOs because BusyBox init has no native dependency graph or notification protocol. These functional boots do not form an equivalent timing set and must not be ranked against one another. The Rynit fixture contains `0.1.0-37`, not the current 1.0.0 package.

The six initial fixtures have no separate serial PID 1-ready marker; they report manager entry and workload readiness together, followed by serial login. BusyBox emits a distinct PID 1 marker, then a service-ready marker, then the login prompt. The BusyBox functional run discards all timestamps. A future KVM runner still needs separately retained PID 1, essential-service, and login times for every system.

## Package discovery and source-build status

The package discovery probes ran as disposable TCG guests and are not benchmark samples. After `pacman -Sy --noconfirm`, the Artix `system`, `galaxy`, and `world` databases had no package named `sysvinit`, `busybox`, `shepherd`, or `finit`. The refreshed Arch `core` and `extra` databases had no `sysvinit` package, but offered BusyBox `1.36.1-4` from `extra`; that package was later installed and booted in the separate BusyBox fixture. GNU Shepherd was source-build attempted in an Arch overlay. Finit was not source-built or searched outside the checked Artix databases.

SysVinit's official `3.18` source archive was pinned by SHA-256 `793d7427e219f1ccf122e7c55655cef5f3419adc620ec2ee0ed557e8c94b438f` and staged inside disposable Arch overlays. The first provisioning attempt stopped because the Arch guest had no pacman servers configured. The mirror was configured inside the guest on the next attempt; pacman installed `base-devel` and its 34 dependencies. The first compile reported that GCC could not execute `cc1`, although `/usr/lib/gcc/x86_64-pc-linux-gnu/16/cc1` existed. A separate `COMPILER_PATH` check compiled a trivial C program successfully. Subsequent source build commands returned without creating the expected `src/init` executable, and the preparation script stopped before installation. SysVinit was not booted. The exact failed serial records and hashes are listed in [sysvinit-preparation.SHA256SUMS](sysvinit-preparation.SHA256SUMS); no timing or speed result is claimed.

GNU Shepherd `1.0.9` was pinned from `https://ftp.gnu.org/gnu/shepherd/shepherd-1.0.9.tar.gz` (SHA-256 `e488c585c8418df6e8f476dca81b72910f337c9cd3608fb467de5260004000d6`) with Guile Fibers `1.1.0` from `https://github.com/wingo/fibers/releases/download/v1.1.0/fibers-1.1.0.tar.gz` (SHA-256 `a06698a3a41b608d5b3d3b46561cb4607d0f228d5c6c7fa12b2e420a751a1fd3`). The disposable Arch build overlay used the pinned `7.3.6-artix1-1` kernel/initramfs from `arch.compare-systemd-r3`, QEMU `11.1.3` TCG, 4 vCPUs, 4096 MiB, Q35, CPU `max`, VirtIO QCOW2, serial `ttyS0`, and no display or audio device. The guest installed `base-devel 1-2` and Guile `3.0.12-1`.

The first Shepherd source attempt reached Fibers `./configure` and failed with `C compiler cannot create executables`. A separate compiler probe showed `collect2: fatal error: cannot find 'ld'` even though `/usr/bin/ld` was present. One repair appended `/usr/bin` to the guest `COMPILER_PATH`; a direct trivial C link then returned status 0, but Fibers `./configure` still failed with the same compiler-probe message. Work stopped after that one repair; no Shepherd install or boot was attempted. The first preparation serial log was replaced when the existing overlay was resumed, so the manifest lists the retained retry and subsequent diagnostic traces, not that overwritten trace. Hashes are in [shepherd-preparation.SHA256SUMS](shepherd-preparation.SHA256SUMS). This is a source-build blocker, not a performance result.

The exact TCG preparation commands were:

```sh
RYNIT_LAB_STATE=/mnt/Games2/rynit/vm/state RYNIT_LAB_ACCEL=tcg \
  python3 vm/lab.py prepare-shepherd \
  --output /mnt/Games2/rynit/vm/state/arch.compare-shepherd-r2.qcow2

RYNIT_LAB_STATE=/mnt/Games2/rynit/vm/state RYNIT_LAB_ACCEL=tcg \
  python3 vm/lab.py prepare-shepherd --resume \
  --output /mnt/Games2/rynit/vm/state/arch.compare-shepherd-r2.qcow2
```

## BusyBox TCG functional follow-up

A shell-based native inittab adapter avoided the helper build and installed Arch BusyBox `1.36.1-4` inside a disposable Arch guest. The accepted fixture was booted once under TCG with the fixed 45-second functional timeout. The trace verifies `RYNIT_BUSYBOX_PID1_READY`, `RYNIT_BUSYBOX_READY workers=a,b,c getty=started`, and the serial login prompt. No timing values were retained.

The BusyBox workload uses one sequential inittab `sysinit` action for `mount -a`, the BusyBox hostname applet, and loopback setup. BusyBox `respawn` actions run workers `a`, `b`, and `c`; blocking FIFOs provide the `a`/`b` dependency edges and service-ready notifications. A FIFO watcher waits for those workers and getty before writing the ready marker. This adapter changes the manager implementation while retaining the same essential actions and readiness condition.

The first source-helper preparation stalled fetching `cc` from crates.io. The first shell-adapter install attempt lacked guest DNS; the next synchronized package databases and downloaded BusyBox but failed signature verification because the Arch keyring was uninitialized. A third attempt initialized and populated the Arch keyring, installed the pinned package, and verified its `init` applet. The first functional boot found a missing hostname command and readiness workers that exited. The accepted refresh used the BusyBox hostname applet and persistent FIFO readers. A separate probe of the earlier interrupted partial disk reached Bash only at its 45-second limit while recovering the ext4 journal; it is not a benchmark sample. The provisioning and failed functional traces, with reasons, remain on Games2 and their digests are recorded in the manifests above.

`vm/compare_fixture.py` has service adapters for Rynit, Dinit, OpenRC, runit, s6, systemd, BusyBox init, SysVinit, and GNU Shepherd. `vm/lab.py prepare-busybox` provisions BusyBox; `prepare-sysvinit` and `prepare-shepherd` attempt pinned source builds in disposable Arch overlays. `vm/guest-compare-init.sh` dispatches the first six managers. SysVinit remains unintegrated because its source build did not yield the expected executable. GNU Shepherd has a staged service definition, but its Fibers dependency failed configure and there is no verified boot. Finit has no Artix package and no source-built guest. None of SysVinit, GNU Shepherd, or Finit has a verified functional boot or timing.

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
