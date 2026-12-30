# Rynit

[![Host checks](https://github.com/deactivated0/rynit/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/deactivated0/rynit/actions/workflows/ci.yml)

**Independent Rust Linux init system and service manager, designed for all Linux distributions.**

Rynit is designed for Linux distributions across the spectrum, from Linux From Scratch and source-built systems to Arch, Debian, Ubuntu, Fedora, RHEL, Gentoo, NixOS, Void Linux, and more. The manager is built around Linux kernel interfaces and Rynit's own unit format, rather than a particular distribution's package manager.

Rynit can run as system PID 1 or as a per-user service manager. It supervises services, coordinates startup and shutdown, manages cgroups, and provides a control CLI, structured logging, and boot analysis tools.

**Portability is the project goal. Validation is narrower today.** Rynit 1.0.0 and its package integration have been validated on Artix Linux x86_64. Rynit targets all Linux distributions and systems. The init systems below are comparison targets for minimal console boots. A functional check asks whether a guest booted and reached its test markers; it does not measure speed. TCG is software emulation. KVM uses hardware acceleration and is required for the timing results in this comparison. See the [plain-language benchmark guide](benchmarks/reading-guide.md) for the terms used in the tables.

## Linux init systems and benchmark scope

The first table says whether each test VM reached its expected screen or service marker. **That tells us whether the test worked, not how fast it was.** Rynit `1.0.0-3` has completed separate 30-pair KVM comparisons with Dinit `0.23.0-1`, OpenRC, runit, s6/s6-rc, and upstream systemd on matched console workloads. Current comparisons with systemd-liberated, SysVinit, BusyBox init, GNU Shepherd, and Finit remain unmeasured. These workload-specific results do not establish an overall speed winner.

| System being tested | Did it reach the expected screen or service? | Timed boots completed (30 needed) | Can this test compare speed? |
| --- | --- | ---: | --- |
| systemd 262.2-1 | Yes — services, login, and shutdown markers appeared (Arch VM) | 30 / 30 | Matched console timing available; see [report](benchmarks/results/rynit-1.0.0-3-current-3f26135-systemd-kvm-r1/README.md) |
| SysVinit | Yes — services, login, and poweroff passed a software-emulated VM check | 0 / 30 | No timed result |
| OpenRC | Yes — services and login appeared (Artix VM) | 30 / 30 | Matched console timing available; see [report](benchmarks/results/rynit-1.0.0-3-current-3f26135-openrc-kvm-r1/README.md) |
| runit | Yes — services and login appeared (Artix VM) | 30 / 30 | Matched console timing available; see [report](benchmarks/results/rynit-1.0.0-3-current-3f26135-runit-kvm-r1/README.md) |
| s6 and s6-rc | Yes — services and login appeared (Artix VM) | 30 / 30 | Matched console timing available; see [report](benchmarks/results/rynit-1.0.0-3-current-3f26135-s6-kvm-r1/README.md) |
| Dinit | Yes — services and login appeared (Artix VM) | 30 / 30 | Matched console timing available; see [report](benchmarks/results/rynit-1.0.0-3-current-3f26135-dinit-kvm-r1/README.md) |
| BusyBox init | Yes — init, services, and login appeared (Arch VM) | 0 / 30 | No timed result |
| GNU Shepherd | Yes — services, login, and poweroff passed a software-emulated VM check | 0 / 30 | No timed result |
| Finit | Yes — fresh and refreshed TCG fixture paths share the tmpfiles adaptation and reach service/login markers ([latest check](benchmarks/results/finit-console-tcg-r2/README.md)) | 0 / 30 | No timed result; TCG verifies function only |
| Rynit | Yes — current-source PID 1 boot reached login and shut down cleanly; a separate headless Wayland session reached desktop readiness. [Console check](benchmarks/results/artix-current-source-tcg-smoke-r1/README.md) · [Fresh deploy and smoke check](benchmarks/results/artix-current-source-deploy-tcg-r1/README.md) · [Desktop check](benchmarks/results/artix-current-source-tcg-desktop-r1/README.md) | 30 / 30 in the older paired runs | Matched Dinit, OpenRC, runit, s6, and systemd timing reports available for the older build |

The current-source console and headless desktop checks use QEMU TCG, which is
software emulation. Their timestamps are functional diagnostics and are not
included in the speed table below. The desktop check does not validate a
physical display, Quickshell, GPU acceleration, or game performance. No GPU,
passthrough, or gaming test was run.

A fair speed comparison needs the same workload, VM resources, and finish point. Against Dinit, paired login timing does not establish a winner: the Rynit-minus-Dinit median was −0.030 s, with a 95% interval from −0.386 to +0.340 s. Against OpenRC, Rynit reached the login prompt 0.735 s sooner at the paired median, with a 95% interval from 0.474 to 0.862 s sooner. Against runit and s6, login intervals also cross zero, so those runs do not establish a login winner. The service-readiness interval favored Rynit against s6. Rynit reached the kernel poweroff marker sooner in all 30 pairs against Dinit, OpenRC, runit, and s6. In the separate systemd run, Rynit reached the workload marker about 1.99 s sooner and login about 1.83 s sooner at the paired medians; the intervals excluded zero. Rynit poweroff was about 0.66 s sooner in 29/30 pairs. That comparison used an Arch root with the same Artix kernel and initramfs for both managers. Rynit PID 1 PSS and full supervisor PSS were lower than Dinit and systemd but higher than OpenRC, runit, and s6. The test ran on a Ryzen 5 3600 host with a 7.4.0-lfs-x86_64 kernel, not the target CachyOS kernel. See the [Dinit report](benchmarks/results/rynit-1.0.0-3-current-3f26135-dinit-kvm-r1/README.md), the [OpenRC report](benchmarks/results/rynit-1.0.0-3-current-3f26135-openrc-kvm-r1/README.md), the [runit report](benchmarks/results/rynit-1.0.0-3-current-3f26135-runit-kvm-r1/README.md), the [s6 report](benchmarks/results/rynit-1.0.0-3-current-3f26135-s6-kvm-r1/README.md), the [systemd report](benchmarks/results/rynit-1.0.0-3-current-3f26135-systemd-kvm-r1/README.md), the [full scope report](benchmarks/results/linux-init-console-scope-r1/README.md), and its [historical machine-readable results](benchmarks/results/linux-init-console-scope-r1/performance-summary.json).

### Boot, login, command, and shutdown times

These are medians from separate 30-pair KVM runs. Rynit `1.0.0-3` was built from source commit `3f26135`; each row compares it with the named init system. Times are seconds; a smaller number means that event happened sooner. “Not measured” means no timing was collected. The VM loaded the kernel directly, so the QEMU-to-login column excludes firmware and bootloader time. The systemd pair used the same Arch root and Artix kernel/initramfs for both managers. See the [plain-language benchmark guide](benchmarks/reading-guide.md), [Dinit report](benchmarks/results/rynit-1.0.0-3-current-3f26135-dinit-kvm-r1/README.md), [OpenRC report](benchmarks/results/rynit-1.0.0-3-current-3f26135-openrc-kvm-r1/README.md), [runit report](benchmarks/results/rynit-1.0.0-3-current-3f26135-runit-kvm-r1/README.md), [s6 report](benchmarks/results/rynit-1.0.0-3-current-3f26135-s6-kvm-r1/README.md), and [systemd report](benchmarks/results/rynit-1.0.0-3-current-3f26135-systemd-kvm-r1/README.md).

| System in paired run | Kernel starts → PID 1-ready marker (s) | PID 1-ready marker → `login:` prompt (s) | QEMU starts → `login:` prompt (s) | `login:` prompt → shell ready (s) | Service command → response (s) | Shutdown request → kernel poweroff marker (s) |
|---|---:|---:|---:|---:|---:|---:|
| Rynit (Dinit comparison) | 2.154 | 1.220 | 4.265 | Not measured | Not measured | 0.309 |
| Dinit 0.23.0-1 | 2.340 | 1.241 | 4.378 | Not measured | Not measured | 1.599 |
| Rynit (OpenRC comparison) | 3.023 | 1.607 | 5.813 | Not measured | Not measured | 0.321 |
| OpenRC | 3.624 | 1.741 | 6.535 | Not measured | Not measured | 1.189 |
| Rynit (runit comparison) | 2.356 | 1.307 | 4.592 | Not measured | Not measured | 0.339 |
| runit | 2.518 | 1.409 | 4.755 | Not measured | Not measured | 2.954 |
| Rynit (s6 comparison) | 2.802 | 1.560 | 5.265 | Not measured | Not measured | 0.207 |
| s6 | 3.207 | 1.500 | 5.533 | Not measured | Not measured | 3.545 |
| Rynit (systemd comparison) | Not measured | Not measured | 3.994 | Not measured | Not measured | 0.266 |
| systemd (upstream 262.2-1) | Not measured | Not measured | 5.737 | Not measured | Not measured | 0.935 |
| Liberated systemd | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| SysVinit | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| BusyBox init | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| GNU Shepherd | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |

Each Rynit plus comparator group is its own paired run. Compare systems within a group; results across groups are not one experiment. The systemd run measured manager-entry-to-workload-ready separately: Rynit's median was 0.218 s versus 2.164 s for systemd. That marker is not the PID 1 initialization-only boundary shown in the first two columns. This is a matched console workload, not a full desktop boot or an overall ranking.

### Binary size and resource snapshot

The latest Rynit size check used source commit `11b8d77` and measured the x86-64 startup program after removing debug-only information. In that check, the compact build file was 20.1% smaller than the portable build file. Other systems do not yet have matching executable-size measurements. The current paired runs also record PID 1 and supervisor memory. MiB is a unit for file and RAM size. RSS counts RAM pages used by a process; PSS fairly splits shared pages between the processes using them.

| System or Rynit build | Program file size on disk | RAM used while running |
|---|---:|---|
| Rynit portable | 1,762,816 bytes (1.68 MiB) | Not measured |
| Rynit compact | 1,408,432 bytes (1.34 MiB) | Not measured |
| Rynit 1.0.0-3 | Not measured | PID 1 PSS: 1.91–1.97 MiB in Artix runs; 1.90 MiB in the systemd comparison |
| Dinit 0.23.0-1 | Not measured | PID 1 PSS: 2.94 MiB |
| OpenRC | Not measured | PID 1 PSS: 0.28 MiB; supervisor group: 2.55 MiB |
| runit | Not measured | PID 1 PSS: 0.64 MiB; supervisor group: 2.72 MiB |
| s6 | Not measured | PID 1 PSS: 0.55 MiB; supervisor group: 4.16 MiB |
| systemd (upstream 262.2-1) | Not measured | PID 1 RSS: 15.03 MiB; PSS: 13.52 MiB in the matched Arch-root run |
| Liberated systemd | Not measured | Not measured |
| SysVinit | Not measured | Not measured |
| BusyBox init | Not measured | Not measured |
| GNU Shepherd | Not measured | Not measured |

The size results compare two Rynit build profiles only. They do not establish that Rynit is smaller or faster than another init system. The current Rynit/Dinit, Rynit/OpenRC, Rynit/runit, Rynit/s6, and Rynit/systemd runs also measured PID 1 memory; see the [Dinit report](benchmarks/results/rynit-1.0.0-3-current-3f26135-dinit-kvm-r1/README.md), [OpenRC report](benchmarks/results/rynit-1.0.0-3-current-3f26135-openrc-kvm-r1/README.md), [runit report](benchmarks/results/rynit-1.0.0-3-current-3f26135-runit-kvm-r1/README.md), [s6 report](benchmarks/results/rynit-1.0.0-3-current-3f26135-s6-kvm-r1/README.md), and [systemd report](benchmarks/results/rynit-1.0.0-3-current-3f26135-systemd-kvm-r1/README.md). See the [current binary-size report](benchmarks/results/current-binary-size-r2/README.md), [historical matched compiler report](benchmarks/results/compiler-lto-r1/README.md), and [compiler profile details](docs/compiler-profiles.md).

### Older init-manager memory results

These older tests used Rynit `0.1.0-54`. They show the RAM share for each system's service-starting program after the test services were ready. The measurement (PSS) splits shared RAM between the programs using it, so smaller numbers mean a smaller share. Values are in MiB, rounded to two decimal places. These results are from an older Rynit version, not `1.0.0`.

| System compared with Rynit | RAM used by Rynit's main manager (MiB) | RAM used by the other system's main manager (MiB) | Full report |
|---|---:|---:|---|
| Dinit | 1.57 | 2.82 | [Artix console](benchmarks/results/matched-dinit-current-source-r1/README.md) |
| s6 | 1.57 | 0.55 | [Artix console](benchmarks/results/matched-s6-current-source-r1/README.md) |
| runit | 1.57 | 0.64 | [Artix console](benchmarks/results/matched-runit-current-source-r1/README.md) |
| OpenRC | 1.57 | 0.29 | [Artix console](benchmarks/results/matched-openrc-current-source-r1/README.md) |
| systemd | 1.59 | 13.53 | [Arch root with Artix kernel](benchmarks/results/matched-systemd-current-source-r1/README.md) |

This table compares only the main startup manager's memory. The s6, runit, and OpenRC reports also give memory for all supervisor processes, including helpers. The systemd row uses an Arch root because Artix does not provide systemd as an init choice.

### Historical boot-speed context

These older hardware-accelerated tests used Rynit `0.1.0-61` and ran 30 boots for each comparison. “Services ready” means the required test services said they were running. “Login prompt” means the console displayed `login:`. The values are the middle time from each set, in milliseconds; smaller means that event happened sooner. Each row is a separate test, not one overall ranking. These are not measurements of Rynit `1.0.0`. Current Rynit comparisons with Dinit, OpenRC, runit, s6/s6-rc, and systemd are reported above; the remaining current-version comparisons are still unmeasured.

| System compared with Rynit | Rynit: required services ready (ms) | Other system: required services ready (ms) | Rynit: `login:` appears (ms) | Other system: `login:` appears (ms) | Repeated boots per system |
| --- | ---: | ---: | ---: | ---: | ---: |
| systemd | 9.649 | 222.992 | 2,480.451 | 2,688.393 | 30 |
| SysVinit | Not measured | Not measured | Not measured | Not measured | 0 |
| OpenRC | 753.432 | 1,601.481 | 5,131.065 | 6,172.398 | 30 |
| runit | 246.210 | 271.288 | 4,025.722 | 3,921.688 | 30 |
| s6 and s6-rc | 22.560 | 48.719 | 2,620.668 | 2,693.200 | 30 |
| Dinit | 24.157 | 76.828 | 2,979.413 | 3,214.657 | 30 |
| BusyBox init | Not measured | Not measured | Not measured | Not measured | 0 |
| GNU Shepherd | Not measured | Not measured | Not measured | Not measured | 0 |
| Finit | Not measured | Not measured | Not measured | Not measured | 0 |

The detailed report includes average times, fastest and slowest runs, variation, and uncertainty ranges. It also records earlier SysVinit and GNU Shepherd setup failures and the initial Rynit package-check failure and passing follow-up. Later software-emulated functional checks reached login and poweroff for SysVinit and GNU Shepherd; their KVM timing results remain unmeasured. Older tables include P95 where the saved sample supports it; P99 is omitted because 30 boots are too few for a useful estimate. TCG functional boot durations are not performance results.

## Features

- Single-threaded, event-driven PID 1 using epoll, signalfd, timerfd, pidfds, and child reaping.
- Dependency-aware parallel startup, readiness tracking, startup deadlines, watchdogs, configurable restart limits, and reverse-order shutdown.
- Service, exec, forking, oneshot, notification, socket, timer, path, mount, automount, swap, crypt, target, and user-manager workflows.
- Cgroup v2 process containment, CPU and I/O weights, memory and task limits, and bounded service-managed delegation.
- Transactional configuration reloads and validated compiled unit graphs with text-configuration fallback.
- Authenticated Unix-socket control, service logs, persistent log history, and event-driven log following.
- Optional gaming workload management through cgroups.
- Optional systemctl command translation and reviewed migration from supported Dinit and systemd unit definitions.

## Distribution integration

The core manager uses Linux kernel facilities and Rynit unit files. Distribution integration supplies the package format, default service definitions, early-boot setup, and recovery path.

For a new distribution, integration normally includes:

1. A native package or a documented source installation method.
2. Service definitions for that distribution's devices, networking, logging, seats, audio, and desktop services.
3. Bootloader and initramfs configuration for starting Rynit as PID 1.
4. A recovery entry that can start the existing init or a rescue environment.
5. Tests for clean boot, service management, shutdown, upgrades, and recovery.

Systems that currently use systemd can evaluate Rynit from a separate boot entry while keeping the existing boot and recovery entries available. Rynit's optional systemctl translator does not replace the systemd manager API and does not provide full unit compatibility. Review migration output and service behavior before using it.

NixOS, immutable systems, source-built systems, and distributions with different initramfs or service conventions may need additional integration. Do not assume that a portable binary alone is a complete distribution port.

## Install on Artix Linux

Artix is the only distribution with package recipes and release VM validation in this repository. The Artix PKGBUILDs, service package, desktop integrations, and optional compatibility and gaming packages are in [packaging/artix](packaging/artix/).

Build and install the core package set from a clean checkout on Artix:

~~~sh
cp packaging/artix/PKGBUILD PKGBUILD
makepkg -si
~~~

The current split PKGBUILD produces package revision `1.0.0-3`. Its current-
source Artix package check and mount re-execution result are in the [validation
report](docs/current-source-artix-validation-20261230.md). The original
`1.0.0-2` release package install, serial smoke boot, and Dinit recovery boot
are recorded in the [release validation report](docs/package-validation-1.0.0-2.md).

Optional packages include rynit-artix, rynit-compat, rynit-gaming, and rynit-migrate. Each has its own PKGBUILD under packaging/artix. Built package archives are not stored in the source repository. Rynit has no mandatory systemd dependency.

For other distributions, use the build instructions below as a development build. They do not install or configure Rynit as PID 1.

## Build from source

Install Rust and the native build dependencies required by your distribution. Workspace tests also build a PAM fixture, so install the PAM development files and linker library where your distribution packages them.

~~~sh
cargo build --locked --release --workspace
cargo test --locked --workspace
~~~

The portable x86_64 build uses the optimized workspace release profile:

~~~sh
./scripts/build.sh portable --workspace
~~~

The Artix package recipe builds `rynctl` separately with `opt-level=z`, based
on a counterbalanced host IPC profile; the PID 1 executable and other tools
remain on the portable `opt-level=3` profile. `./scripts/build.sh rynctl-compact`
reproduces that CLI build. See the [profile measurements and
limits](docs/compiler-profiles.md#rynctl-command-response-profile).

The portable release is dynamically linked against glibc by default. Static builds are available as an option, but that does not by itself establish support for every libc or distribution. The optional zen2 profile uses Ryzen Zen 2 instructions and should only be used on compatible CPUs. Build settings are documented in [compiler profiles](docs/compiler-profiles.md).

The portable x86_64 build includes rynit, rynctl, rynlog, rynlogd, rynalyze, the optional systemctl translator, migration and gaming tools, and helper executables.

## Test in an isolated Artix VM

The included QEMU lab provisions disposable Artix Linux x86_64 guests. It keeps VM images, Cargo caches, and temporary files under its configured state directory. Guest package and boot changes stay inside the VM. The lab keeps a Dinit recovery entry and does not change the physical host's init or bootloader.

Release QCOW2 images and serial traces are local lab artifacts and are intentionally excluded from this source repository. A linked QCOW2 overlay requires its backing image; keep both together.

~~~sh
RYNIT_LAB_ACCEL=tcg python3 vm/lab.py deploy \
  --build-in-guest --with-extras all --desktop-guest --linked \
  --base vm/state/artix.base.qcow2 \
  --output vm/state/artix-rynit-1.0.0-release.qcow2

RYNIT_LAB_ACCEL=tcg python3 vm/lab.py test smoke \
  --image vm/state/artix-rynit-1.0.0-release.qcow2
RYNIT_LAB_ACCEL=tcg python3 vm/lab.py test delegation \
  --image vm/state/artix-rynit-1.0.0-release.qcow2
RYNIT_LAB_ACCEL=tcg python3 vm/lab.py test desktop \
  --image vm/state/artix-rynit-1.0.0-release.qcow2
RYNIT_LAB_ACCEL=tcg python3 vm/lab.py test dinit \
  --image vm/state/artix-rynit-1.0.0-release.qcow2
~~~

Use RYNIT_LAB_ACCEL=kvm when the account can access /dev/kvm. TCG runs establish functional behavior and do not measure performance.

## Performance and benchmarks

Rynit focuses on low overhead and responsive service management. Performance claims must name the exact source version, build, workload, host, guest, and measurement method.

The benchmarks directory contains harnesses and historical reports for boot scheduling, service readiness, shutdown, process launch, memory use, and manager comparisons. Results apply only to their recorded version and test conditions. They do not establish that Rynit is faster than another init system on other hardware or distributions. User-manager IPC measurements do not establish system boot improvements.

## Security and limits

System IPC authenticates root peers with kernel credentials. Unit files and caches are bounded and validated. Service capabilities, seccomp, namespaces, resource limits, and delegated cgroups are opt-in and fail closed when requested kernel support is missing.

Full process-tree containment requires a unified cgroup v2 hierarchy. Without it, the process-group fallback cannot contain a descendant that creates another session. Filesystem operations such as configuration reads, state synchronization, and shutdown can wait on a stalled filesystem. See the [threat model](docs/security.md) and [installation and recovery guide](docs/installation.md).

## Documentation

- [Architecture](docs/architecture.md)
- [Installation and recovery](docs/installation.md)
- [Artix integration](docs/artix-foundation.md)
- [Desktop session](docs/desktop-session.md)
- [Gaming workload policy](docs/gaming.md)
- [Unit definitions and migration](docs/units.md)
- [Local control protocol R1](docs/ipc.md)
- [Privacy and local data](docs/privacy.md)
- [Release notes](docs/release-notes-1.0.0.md)
- [Benchmark methodology and historical results](benchmarks/README.md)

## License

Rynit is licensed under the [MIT License](LICENSE).
