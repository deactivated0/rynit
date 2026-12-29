# Linux init console scope status

Status updated on 2026-12-28. This report records which guest setups reached their test markers; it is not a speed comparison. For plain-language definitions of terms used below, see the [benchmark reading guide](../../reading-guide.md).

## Performance status

No speed samples were collected. This account cannot access `/dev/kvm`, so QEMU TCG was used only to check that guests booted and reached their test markers. TCG times are not used as speed results. The plan is 30 KVM boots for each system; the current count is 0 of 30. With zero valid runs, an average or percentile cannot be calculated. The missing values are not zero milliseconds. The login-marker parser passed a TCG functional check, but it has no KVM timing samples. The same counts and empty timing fields are in [performance-summary.json](performance-summary.json).

QEMU 11.1.3 is available in the Games2-local bundle at `vm/state/vendor/usr/bin/qemu-system-x86_64`; it was not on the shell's default `PATH`. The execution environment reported Linux From Scratch x86_64, kernel `7.4.0-lfs-x86_64`, and an AMD Ryzen 5 3600. No host permissions or configuration were changed.

## Requested phase timings

All cells are **Not measured**. The current KVM matrix has no valid timing runs, and TCG functional checks are not timing evidence. [Liberated systemd](https://github.com/Sba-Stuff/liberated-systemd) is listed as requested but has no pinned release or guest fixture in this matrix. It is a systemd fork, not a separately designed init architecture. Finit remains included from the original benchmark scope.

| Init system | Kernel starts → init starts | Init starts → `login:` appears | Boot starts → `login:` appears | `login:` → shell is ready | `rynctl` command returns | Shutdown finishes |
|---|---|---|---|---|---|---|
| Rynit | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| Dinit | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| systemd (upstream) | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| Liberated systemd | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| OpenRC | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| runit | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| s6/s6-rc | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| SysVinit | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| BusyBox init | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| GNU Shepherd | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| Finit | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |

The first column measures kernel startup until the init manager starts. The second measures from that marker until the console shows `login:`; the third measures from QEMU launch until the same prompt. The last three columns would measure a user shell, one management command, and completed poweroff. This run did not authenticate a user, time a command, or wait for shutdown, so those three phases have no measurements. The `login:` marker is detected on the serial console; the marker-writing test helper adds a small amount of measurement overhead. No current timing samples exist for any column.

## Historical boot-speed context

The medians below come from separate 30-pair KVM experiments against Rynit `0.1.0-61`. Each pair is shown as **Rynit / other init**, in milliseconds. “Services ready” ends at the test's required-service marker; “login prompt” ends when the serial console displays `login:`. These older checkpoints do not match the current table above and do not measure Rynit `1.0.0`.

| Other init system | Services ready: Rynit / other init (median, ms) | Login prompt: Rynit / other init (median, ms) |
|---|---:|---:|
| systemd `262.2-1` (Arch root) | 9.649 / 222.992 ms | 2,480.451 / 2,688.393 ms |
| OpenRC `0.64.4-1` | 753.432 / 1,601.481 ms | 5,131.065 / 6,172.398 ms |
| runit `2.3.1-2` | 246.210 / 271.288 ms | 4,025.722 / 3,921.688 ms |
| s6/s6-rc (pinned versions below) | 22.560 / 48.719 ms | 2,620.668 / 2,693.200 ms |
| Dinit `0.23.0-1` | 24.157 / 76.828 ms | 2,979.413 / 3,214.657 ms |

These five historical pairs are context only and are not combined into one ranking. Their per-boot sample JSON, configuration, and summary are archived in [historical-raw](historical-raw/README.md); serial trace files are not included. SysVinit, BusyBox init, GNU Shepherd, Finit, and Liberated systemd have no historical timing result here.

## Other measured footprint numbers

These are medians from separate historical Rynit `0.1.0-61` tests, in KiB. Each pair is **Rynit / other init**. PSS estimates a process's share of RAM by dividing shared pages among the processes that use them. “All supervisor processes” adds related helper processes where the original report measured them.

| Other init system | Main init RAM (Rynit / other, PSS KiB) | All supervisor RAM (Rynit / other, PSS KiB) | Supervisor process count (Rynit / other) |
|---|---:|---:|---:|
| Dinit | 1,822 / 2,902 | Not reported | Not reported |
| OpenRC | 1,824 / 293.5 | 1,824 / 2,366 | 1 / 7 |
| runit | 1,826.5 / 652 | 1,826.5 / 2,053.5 | 1 / 7 |
| s6/s6-rc | 1,824 / 562 | 1,824 / 4,228 | 1 / 18 |
| systemd | 1,851 / 13,871 | Not reported | Not reported |

The current ten-system scope did not collect binary sizes. A separate Rynit-only size-profile test measured 1,143,696 bytes for the packaged reference and 984,472 bytes for an `opt-level=s` build, a 13.9% reduction; that same-source test did not establish faster manager readiness, and login was 18.853 ms slower at the paired median. These values compare two Rynit builds, not Rynit with another init system. See [the size-profile report](../compiler-size-s-r122/README.md).

## Historical matched KVM timings

The current scope above has no timing samples. To give numeric context without treating TCG as a speed test, this section summarizes five older, matched KVM comparisons against Rynit `0.1.0-61`. Each experiment completed 30 paired boots and used its own common service workload. These results are not measurements of current Rynit `1.0.0`, and different rows are separate runs; do not combine them into a cross-system ranking. The historical reports and their setup notes are linked below. Archived per-boot JSON samples, configurations, and summaries are available in [historical-raw](historical-raw/README.md); the serial trace files are not included.

“Services ready” measures from init-manager startup to the marker that says the required test services are ready. “Login prompt” measures from QEMU launch until the serial console shows `login:`. Neither is a full kernel-to-login time. Values are milliseconds. The paired difference is Rynit minus the other init; a negative value means Rynit took less time in that series. The range in parentheses is an uncertainty interval. If it crosses zero, the data do not clearly show which one was faster.

| Other init and version | Matched boot pairs | Services ready: Rynit / other (median, ms) | Difference: Rynit − other (95% interval, ms) | Login prompt: Rynit / other (median, ms) | Difference: Rynit − other (95% interval, ms) | Full report |
|---|---:|---:|---:|---:|---:|---|
| Dinit `0.23.0-1` | 30 | 24.157 / 76.828 | −46.983 (−67.182 to −32.190) | 2,979.413 / 3,214.657 | −213.004 (−435.733 to +18.100) | [details](../matched-dinit-r61/README.md) |
| OpenRC `0.64.4-1` (`libeinfo 0.64.4-1`) | 30 | 753.432 / 1,601.481 | −727.291 (−1,002.961 to −327.566) | 5,131.065 / 6,172.398 | −896.453 (−1,594.333 to −401.113) | [details](../matched-openrc-r61/README.md) |
| runit `2.3.1-2` | 30 | 246.210 / 271.288 | −10.411 (−57.246 to +72.786) | 4,025.722 / 3,921.688 | −37.473 (−116.795 to +86.071) | [details](../matched-runit-r61/README.md) |
| s6 `2.15.1.1-1`, s6-rc `0.8.0.2-2`, execline `2.10.0.0-1`, skalibs `2.16.0.0-1`, s6-linux-init `1.2.0.2-2` | 30 | 22.560 / 48.719 | −27.338 (−31.620 to −20.767) | 2,620.668 / 2,693.200 | −39.035 (−111.514 to +19.146) | [details](../matched-s6-r61/README.md) |
| systemd `262.2-1` | 30 | 9.649 / 222.992 | −213.198 (−216.529 to −206.725) | 2,480.451 / 2,688.393 | −212.234 (−237.162 to −183.829) | [details](../matched-systemd-r61/README.md) |

The next table shows extra detail for each system and checkpoint. Each cell lists **average; fastest–slowest; standard deviation; P95**, all in milliseconds. P95 is the time at or below which 95% of runs finished. P99 is omitted because the original reports did not publish it. The s6 report originally published only medians and paired ranges; its archived per-boot samples now allow these extra summaries.

| Other init | Checkpoint | Rynit (average; fastest–slowest; spread; P95), ms | Other init (average; fastest–slowest; spread; P95), ms |
|---|---|---|---|
| Dinit | Workload ready | 46.745; 15.831–229.751; 50.295; 167.806 | 100.217; 22.879–357.823; 72.431; 300.861 |
| Dinit | Serial login | 3,061.106; 2,630.501–3,732.660; 288.532; 3,651.644 | 3,243.887; 2,788.359–3,894.283; 330.455; 3,841.172 |
| OpenRC | Workload ready | 787.052; 168.455–1,492.168; 353.878; 1,393.788 | 1,590.856; 513.288–2,927.703; 605.688; 2,651.443 |
| OpenRC | Serial login | 5,248.502; 3,544.749–6,576.942; 749.425; 6,423.209 | 6,210.925; 4,191.003–7,995.312; 838.261; 7,698.463 |
| runit | Workload ready | 348.410; 22.987–1,251.137; 290.625; 826.898 | 364.873; 32.644–1,127.326; 270.279; 774.578 |
| runit | Serial login | 3,866.869; 2,538.574–5,993.540; 914.967; 5,322.901 | 3,828.211; 2,583.798–5,807.208; 879.766; 5,092.658 |
| s6/s6-rc | Workload ready | 40.909; 15.116–483.643; 85.292; 108.659 | 55.004; 41.681–137.218; 20.530; 106.464 |
| s6/s6-rc | Serial login | 2,674.263; 2,544.331–3,185.218; 157.621; 3,163.863 | 2,694.262; 2,545.542–3,083.225; 114.294; 2,862.406 |
| systemd | Workload ready | 10.563; 7.914–19.531; 2.919; 17.694 | 224.729; 210.845–246.879; 9.160; 240.744 |
| systemd | Serial login | 2,488.310; 2,447.212–2,574.246; 31.608; 2,548.960 | 2,736.404; 2,633.995–3,424.082; 155.981; 3,074.562 |

The systemd comparison used an Arch root with the same Artix kernel and initramfs for both managers; it is a separate distro context from the Artix rows. The old Rynit-to-target readiness intervals for Dinit login, s6 login, and runit readiness/login include zero and do not establish a timing winner for those metrics. SysVinit, BusyBox init, GNU Shepherd, and Finit have no matched KVM timing result in this scope.

Historical median ratios (Rynit `0.1.0-61` relative to the listed target; negative means the Rynit median was lower) are: Dinit, workload ready −68.56% and serial login −7.32%; OpenRC, −52.95% and −16.87%; runit, −9.24% and +2.65%; s6/s6-rc, −53.69% and −2.69%; systemd, −95.67% and −7.73%. These are calculated from the two reported sample medians, not medians of paired percentage changes. They are separate 30-boot historical experiments, not a single ranking. The paired difference intervals above include zero for Dinit login, runit readiness and login, and s6 login; those rows do not show a resolved paired timing advantage.

The machine-readable copy of these published summaries is [historical-paired-context.json](historical-paired-context.json). It records the missing raw-sample status instead of presenting the summarized values as raw data.

## Functional-only console matrix

The six initial fixtures each booted once in randomized order under TCG. A separate BusyBox follow-up used the same 4 virtual CPUs, 4 GiB RAM, Q35 virtual machine, CPU model `max`, VirtIO snapshot disk, serial console, and 45-second functional timeout. TCG timestamps are not retained as speed evidence.

These software-emulated boots checked whether each setup worked; they did not produce speed results. Each system still has 0 valid KVM timing runs out of 30 requested (0 of 300 overall). The four checkpoints are init startup, time to the login prompt, required-service readiness, and serial login. With zero valid samples, there is no average, median, or percentile to show. “Unavailable” does not mean zero milliseconds.

| Init system | Version tested | Guest OS and kernel | What the emulated check reached | Valid timed boots (of 30) | Valid samples (init / login / services / prompt) | Timing results |
|---|---|---|---|---:|---|---|
| Rynit | `0.1.0-37` | Artix, `7.3.8-artix1-1` | Workload marker and serial login verified | 0/30 | 0 / 0 / 0 / 0 | unavailable |
| Dinit | `0.23.0-1` | Artix, `7.3.7-artix1-1` | Workload marker and serial login verified | 0/30 | 0 / 0 / 0 / 0 | unavailable |
| OpenRC | `0.64.1-2` | Artix, `7.3.6-artix1-1` | Workload marker and serial login verified | 0/30 | 0 / 0 / 0 / 0 | unavailable |
| runit | `2.3.1-2` | Artix, `7.3.6-artix1-1` | Workload marker and serial login verified | 0/30 | 0 / 0 / 0 / 0 | unavailable |
| s6/s6-rc | `s6 2.15.1.1-1`; `s6-rc 0.8.0.2-2`; `s6-linux-init 1.2.0.2-2` | Artix, `7.3.7-artix1-1` | Workload marker and serial login verified | 0/30 | 0 / 0 / 0 / 0 | unavailable |
| systemd | `262.2-1` | Arch, `7.3.6-artix1-1` | Workload marker and serial login verified | 0/30 | 0 / 0 / 0 / 0 | unavailable; kept separate from Artix results |
| SysVinit | `3.18` source archive; guest install failed | Arch, `7.3.6-artix1-1` | Not booted; expected init executable missing after build | 0/30 | 0 / 0 / 0 / 0 | unavailable; blocked before boot |
| BusyBox init | `1.36.1-4` | Arch, `7.3.6-artix1-1` | PID 1, workload-ready, and serial login verified | 0/30 | 0 / 0 / 0 / 0 | unavailable; TCG functional check only |
| GNU Shepherd | `1.0.9` source; Fibers `1.3.0` | Arch build overlay from `arch.compare-systemd-r3`; kernel `7.3.6-artix1-1` | One TCG attempt timed out before Shepherd startup; no verified pass | 0/30 | 0 / 0 / 0 / 0 | unavailable; unusable installed module tree |
| Finit | Finit `4.17`; libite `2.6.2`; libuev `2.4.1` | Arch, `7.3.6-artix1-1` | 2 TCG passes: PID 1 marker, service-ready marker, and serial login verified | 0/30 | 0 / 0 / 0 / 0 | unavailable; functional-only |

Each of the four `n` values is a separate valid KVM sample count for kernel-to-PID 1, PID 1-to-login prompt, essential-service readiness, and serial TTY login. Because each is zero, medians, P95 values, and 95% confidence intervals cannot be computed. These null values do not represent zero milliseconds.

Liberated systemd is an additional requested table row, but is outside this ten-system runner: no release or commit was pinned, no guest was prepared, and no performance boot was attempted.

The six initial package versions come from their guest deployment records. The checked-in [configuration](configuration.json) pins those images, kernels, and initramfs files by SHA-256. The separate [BusyBox configuration](busybox-configuration.json) records its pinned package, image backing chain, kernel, VM settings, and adapter differences; [busybox-functional.json](busybox-functional.json) contains the marker results. Finit's pinned image, kernel and initramfs digests, workload configuration, and per-run marker results are in [finit-configuration.json](finit-configuration.json) and [finit-functional.json](finit-functional.json); [finit-functional.SHA256SUMS](finit-functional.SHA256SUMS) records the source, image, and trace digests. The six initial raw serial traces remain on Games2 under `benchmarks/runs/console-functional-20261227T151856Z-bba338fc/`; [raw.SHA256SUMS](raw.SHA256SUMS) lists their digests. BusyBox failed and passing traces are recorded in [busybox-functional.SHA256SUMS](busybox-functional.SHA256SUMS), and package/preparation traces in [busybox-preparation.SHA256SUMS](busybox-preparation.SHA256SUMS). SysVinit source-build and compiler diagnostics are recorded in [sysvinit-preparation.SHA256SUMS](sysvinit-preparation.SHA256SUMS). GNU Shepherd source-build and compiler diagnostics are recorded in [shepherd-preparation.SHA256SUMS](shepherd-preparation.SHA256SUMS). Raw serial traces are omitted from Git under the benchmark repository's existing artifact policy.

The six initial fixtures use separate roots and multiple kernel versions. The systemd fixture uses Arch Linux because systemd is not an Artix init choice. The BusyBox fixture is an Arch overlay cloned from that systemd root and uses the same kernel artifact. Its inittab adapter supplies dependency and readiness behavior with shell scripts and FIFOs because BusyBox init has no native dependency graph or notification protocol. These functional boots do not form an equivalent timing set and must not be ranked against one another. The Rynit fixture contains `0.1.0-37`, not the current 1.0.0 package.

The six initial fixtures have no separate serial PID 1-ready marker; they report manager entry and workload readiness together, followed by serial login. BusyBox emits a distinct PID 1 marker, then a service-ready marker, then the login prompt. The BusyBox functional run discards all timestamps. A future KVM runner still needs separately retained PID 1, essential-service, and login times for every system.

## Package discovery and source-build status

The package discovery probes ran as disposable TCG guests and are not benchmark samples. After `pacman -Sy --noconfirm`, the Artix `system`, `galaxy`, and `world` databases had no package named `sysvinit`, `busybox`, `shepherd`, or `finit`. The refreshed Arch `core` and `extra` databases had no `sysvinit` package, but offered BusyBox `1.36.1-4` from `extra`; that package was later installed and booted in the separate BusyBox fixture. GNU Shepherd and Finit were built from pinned source in disposable Arch overlays after package discovery. Finit's source build and two functional boots succeeded; this is integration evidence only, not timing evidence.

The current Rynit `1.0.0-1` source package release build succeeded in a disposable Artix guest under QEMU TCG, but its initial package `check()` stage stopped with 51 passed and one failed test. `exec_reload_reports_failure_and_enforces_the_service_deadline` failed because its assertion did not find the expected `ExecReload exited with status 1` text in stderr. A follow-up full in-guest Rust test run enabled the loopback interface and completed with 332 passed and zero failed, including that ExecReload test; shell completion checks also passed, and the VM powered off cleanly. The original package-check failure has not been reproduced. Its serial trace contains only the assertion text: that version of the assertion did not print the captured `rynctl` output, so the original stderr cannot be recovered and the root cause remains undetermined.

Later diagnostics included an eight-process concurrent TCG rerun of the same test using its original 500 ms fixture deadline; all eight passed. A separate release-binary probe on Artix TCG then completed 10 idle and 30 CPU-loaded `ExecReload=/usr/bin/false` cases at 500 ms, plus 10 CPU-loaded cases at 5 s. All returned the expected exit-status message, left the service active, and shut down cleanly. Its independent 100 ms `sleep 5` deadline control returned the expected timeout. The probe used eight `/usr/bin/yes` guest processes as CPU burners. It did not reproduce the package-check failure; this reduces support for ordinary guest CPU contention in that fixture but does not identify or exclude the original cause. The old serial still does not contain captured `rynctl` stderr. See the [probe report](../exec-reload-diagnostic-r1/README.md), [result](../exec-reload-diagnostic-r1/result.json), and [configuration and hashes](../exec-reload-diagnostic-r1/configuration.json). The current test again uses the original 500 ms deadline for the expected-failure case and retains its exit-status and stderr assertions; the separate 100 ms timeout assertion remains. Eight simultaneous host repetitions and the serial host workspace suite passed with the restored deadline. These are functional checks only and contribute no performance sample. The original package command was:

```sh
RYNIT_LAB_STATE=/mnt/Games2/rynit/vm/state RYNIT_LAB_ACCEL=tcg \
  python3 vm/lab.py deploy --build-in-guest --compare-guest --linked \
  --base /mnt/Games2/rynit/vm/state/artix.compare-r75.qcow2 \
  --output /mnt/Games2/rynit/vm/state/artix.compare-rynit-current-r1.qcow2
```

The raw guest serial log and deployment summary remain on Games2; their digests are in [rynit-current-build-check.SHA256SUMS](rynit-current-build-check.SHA256SUMS). This build-check failure does not change the legacy Rynit `0.1.0-37` functional pass or add timing data.

SysVinit's official `3.18` source archive was pinned by SHA-256 `793d7427e219f1ccf122e7c55655cef5f3419adc620ec2ee0ed557e8c94b438f` and staged inside disposable Arch overlays. The first provisioning attempt stopped because the Arch guest had no pacman servers configured. The mirror was configured inside the guest on the next attempt; pacman installed `base-devel` and its 34 dependencies. The first compile reported that GCC could not execute `cc1`, although `/usr/lib/gcc/x86_64-pc-linux-gnu/16/cc1` existed. A separate `COMPILER_PATH` check compiled a trivial C program successfully. Subsequent source build commands returned without creating the expected `src/init` executable, and the preparation script stopped before installation. SysVinit was not booted. The exact failed serial records and hashes are listed in [sysvinit-preparation.SHA256SUMS](sysvinit-preparation.SHA256SUMS); no timing or speed result is claimed.

GNU Shepherd `1.0.9` was pinned from `https://ftp.gnu.org/gnu/shepherd/shepherd-1.0.9.tar.gz` (SHA-256 `e488c585c8418df6e8f476dca81b72910f337c9cd3608fb467de5260004000d6`) with Guile Fibers `1.3.0` from `https://github.com/wingo/fibers/releases/download/v1.3.0/fibers-1.3.0.tar.gz` (SHA-256 `569b742dbab5680a9a0bcd70843787dabb713c0cc02eb7f594767d762f65503e`). The disposable Arch overlay used the pinned `7.3.6-artix1-1` kernel/initramfs from `arch.compare-systemd-r3`, QEMU `11.1.3` TCG, 4 vCPUs, 4096 MiB, Q35, CPU `max`, VirtIO QCOW2, serial `ttyS0`, and no display or audio device. The guest installed `base-devel 1-2` and Guile `3.0.12-1`.

The first two Fibers `1.1.0` configure attempts failed at the guest C compiler probe, including after a `COMPILER_PATH` repair. A separate archive check then found Shepherd `1.0.9` imports `(fibers io-wakeup)`, which Fibers `1.1.0` does not provide. Switching to pinned Fibers `1.3.0` allowed both source packages to compile. The guest's `make install` nevertheless returned success while leaving Shepherd Scheme source and compiled module files empty. A clean build and explicit module-copy repair still left nested service modules empty; a one-off CLI check printed Shepherd `1.0.9`, but the service module could not be loaded. No verified Shepherd fixture was produced.

One TCG functional attempt used the intermediate candidate image and the fixed 45-second timeout. It timed out in the initramfs recovery shell because `/usr/lib/rynit/guest-compare-shepherd-init.sh` was absent; preparation had stopped before installing that fixture script. It contributes no timing. The source, preparation and functional trace hashes are in [shepherd-preparation.SHA256SUMS](shepherd-preparation.SHA256SUMS) and [shepherd-functional.SHA256SUMS](shepherd-functional.SHA256SUMS). This is an integration blocker, not a performance result.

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

`vm/compare_fixture.py` has service adapters for Rynit, Dinit, OpenRC, runit, s6, systemd, BusyBox init, SysVinit, GNU Shepherd, and Finit. `vm/lab.py prepare-busybox`, `prepare-sysvinit`, `prepare-shepherd`, and `prepare-finit` provision package or pinned-source guests in disposable Arch overlays. `vm/guest-compare-init.sh` starts the shared comparison workload and dispatches native manager services. SysVinit remains unintegrated because its source build did not yield the expected executable. GNU Shepherd's source packages compile with pinned Fibers 1.3.0, but the installed Scheme module tree remains empty or unusable, and no fixture boot is verified. Finit has a verified functional fixture, but no timing sample. SysVinit and GNU Shepherd remain without a verified functional boot; neither has performance data.

## Finit TCG functional follow-up

Finit `4.17` was built with libite `2.6.2` and libuev `2.4.1` from these pinned archives:

| Source | SHA-256 |
|---|---|
| `finit-4.17.tar.gz` | `ca8b489a0ed99c17c0288e9e65e325a8f14af3734dfecf58f516c0a6f884e903` |
| `libite-2.6.2.tar.xz` | `0550ac5670836db85569786e00860d1d6999df8f74005307c290371c990e1dbd` |
| `libuev-2.4.1.tar.xz` | `1d171c572ca48ddd6763f76c54e77d021d4ca7beb007610f7c1fec903511977b` |

The fixture is an Arch Linux guest using kernel `7.3.6-artix1-1`, cloned from the pinned `arch.compare-systemd-r3` base. QEMU was `11.1.3`, with 4 vCPUs, 4096 MiB RAM, Q35, `max` under TCG, VirtIO QCOW2 storage (`cache=none`), VirtIO user networking, no display/audio, and the fixed 45-second functional timeout. Its boot arguments are `root=LABEL=RYNIT_ARCH rw console=ttyS0,115200n8 panic=1 init=/usr/lib/rynit/guest-compare-init.sh rynit.compare=finit rynit.target=compare.target`. The accepted overlay image SHA-256 is `f6d611b57b7a6d3ec32da52e4ba32dcccb5ba62efb83d05094a36bba7b7a1638`; kernel and initramfs hashes are in [finit-configuration.json](finit-configuration.json).

The workload runs mount, hostname, and loopback setup, then workers `a` and `b` with independent prerequisites and worker `c` after both are ready. Finit's native service conditions gate those dependencies. A notification wrapper launches serial `agetty`; the final report task waits for workers and getty. The TTY login/PID 1 trace is on `ttyS0`; the service-ready trace is captured from `ttyS1`. Both accepted boots verified all three markers. The guest logged a nonfatal Arch tmpfiles warning (`Unsupported tmpfiles command 'Q'`); the comparison workload still reached readiness and login.

There were two discarded functional attempts, both using the same 45-second timeout: `console-functional-20261227T204728Z-040aa50d` failed because a stale base image's shared bootstrap did not recognize `finit` (`bootstrap-line=16`); `console-functional-20261227T205126Z-2d75e946` reached Finit startup but the harness only captured `ttyS0`, while the workload-ready marker was emitted on `ttyS1`, and timed out. The harness was fixed to capture the second serial port. It then passed in `console-functional-20261227T205641Z-ee7a72a2` and passed again in `console-functional-20261227T210054Z-c6c785c5` to record the serial-capture configuration explicitly. These are functional passes only; neither retains timing samples. The two failure reasons and accepted marker evidence are also represented in [finit-functional.json](finit-functional.json).

Reproduce preparation and the accepted check from the repository root, keeping VM state on Games2:

```sh
RYNIT_LAB_STATE=/mnt/Games2/rynit/vm/state RYNIT_LAB_ACCEL=tcg \
  python3 vm/lab.py prepare-finit \
  --output /mnt/Games2/rynit/vm/state/arch.compare-finit-r1.qcow2

RYNIT_LAB_STATE=/mnt/Games2/rynit/vm/state RYNIT_LAB_ACCEL=tcg \
  python3 vm/lab.py refresh-finit-bootstrap \
  --base /mnt/Games2/rynit/vm/state/arch.compare-finit-r1.qcow2 \
  --output /mnt/Games2/rynit/vm/state/arch.compare-finit-r2.qcow2

RYNIT_LAB_STATE=/mnt/Games2/rynit/vm/state RYNIT_LAB_ACCEL=tcg \
  python3 benchmarks/console_functional.py \
  --systems finit \
  --image finit=/mnt/Games2/rynit/vm/state/arch.compare-finit-r2.qcow2 \
  --init-version 'finit=Finit 4.17; libite 2.6.2; libuev 2.4.1'
```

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
