# Rynit

**Independent Rust Linux init system and service manager, designed for all Linux distributions.**

Rynit is designed for Linux distributions across the spectrum, from Linux From Scratch and source-built systems to Arch, Debian, Ubuntu, Fedora, RHEL, Gentoo, NixOS, Void Linux, and more. The manager is built around Linux kernel interfaces and Rynit's own unit format, rather than a particular distribution's package manager.

Rynit can run as system PID 1 or as a per-user service manager. It supervises services, coordinates startup and shutdown, manages cgroups, and provides a control CLI, structured logging, and boot analysis tools.

**Portability is the project goal. Validation is narrower today.** Rynit 1.0.0 and its package integration have been validated on Artix Linux x86_64. Rynit targets all Linux distributions and systems. The init systems below are comparison targets for minimal console boots. A functional check asks whether a guest booted and reached its test markers; it does not measure speed. TCG is software emulation. KVM uses hardware acceleration and is required for the timing results in this comparison. See the [plain-language benchmark guide](benchmarks/reading-guide.md) for the terms used in the tables.

## Linux init systems and benchmark scope

The first table checks whether each virtual machine reached its test screen or service marker. **Passing this check means it worked; it does not mean it was fast.** A speed result needs 30 timed boots with the same workload and hardware-accelerated VM settings. None are available right now.

| Init system | Did the basic boot check reach its target? | Timed boots collected (30 planned) | Can speed be compared? |
| --- | --- | ---: | --- |
| systemd | Yes — services and login appeared (Arch VM) | 0 / 30 | No timed result |
| SysVinit | No — the build did not produce its init program | 0 / 30 | No timed result |
| OpenRC | Yes — services and login appeared (Artix VM) | 0 / 30 | No timed result |
| runit | Yes — services and login appeared (Artix VM) | 0 / 30 | No timed result |
| s6 and s6-rc | Yes — services and login appeared (Artix VM) | 0 / 30 | No timed result |
| Dinit | Yes — services and login appeared (Artix VM) | 0 / 30 | No timed result |
| BusyBox init | Yes — init, services, and login appeared (Arch VM) | 0 / 30 | No timed result |
| GNU Shepherd | No — its service setup could not be prepared | 0 / 30 | No timed result |
| Finit | Yes — two checks reached the service and login markers (Arch VM) | 0 / 30 | No timed result |
| Rynit | Yes — login, recovery, and logging checks passed. [Details](benchmarks/results/manager-large-graph-tcg-r1/README.md) | 0 / 30 | No timed result |

A fair speed comparison needs the same service workload, VM resources, and finish point. This account cannot access hardware-accelerated KVM, so these checks provide no valid timed boots and no speed ranking. See the [full scope report](benchmarks/results/linux-init-console-scope-r1/README.md) and [machine-readable results](benchmarks/results/linux-init-console-scope-r1/performance-summary.json).

### Boot, login, command, and shutdown times

These six times are **not measured** for any system yet. “Startup manager” means the program that starts and supervises services. Times are in milliseconds (ms); 1,000 ms is one second. A lower time means the checkpoint happened sooner. “No data” means no valid timed boot was collected, not zero time. See the [plain-language benchmark guide](benchmarks/reading-guide.md) for more detail.

| Init system | Kernel starts → startup manager begins (ms) | Startup manager begins → login prompt appears (ms) | VM starts → login prompt appears (ms) | Login prompt appears → shell is ready (ms) | Service command starts → finishes (ms) | Shutdown requested → VM powers off (ms) |
|---|---|---|---|---|---|---|
| Rynit | No data | No data | No data | No data | No data | No data |
| Dinit | No data | No data | No data | No data | No data | No data |
| systemd (upstream) | No data | No data | No data | No data | No data | No data |
| Liberated systemd | No data | No data | No data | No data | No data | No data |
| OpenRC | No data | No data | No data | No data | No data | No data |
| runit | No data | No data | No data | No data | No data | No data |
| s6 | No data | No data | No data | No data | No data | No data |
| SysVinit | No data | No data | No data | No data | No data | No data |
| BusyBox init | No data | No data | No data | No data | No data | No data |
| GNU Shepherd | No data | No data | No data | No data | No data | No data |

### Binary size and resource snapshot

The latest Rynit size build used source commit `11b8d77` and measured x86-64 init programs after removing debug-only information. The compact build file was 20.1% smaller than the portable build file. No matching file sizes or running-memory measurements are available for the other systems. MiB is a common unit for file and memory size. RSS counts resident pages; PSS divides shared pages between processes, giving a fairer estimate of each process's RAM share.

| Init system or build | Init program size on disk | Timed boots | RAM used while running |
|---|---:|---:|---|
| Rynit portable | 1,762,816 bytes (1.68 MiB) | 0 | No data |
| Rynit compact | 1,408,432 bytes (1.34 MiB) | 0 | No data |
| Dinit | No data | 0 | No data |
| systemd (upstream) | No data | 0 | No data |
| Liberated systemd | No data | 0 | No data |
| OpenRC | No data | 0 | No data |
| runit | No data | 0 | No data |
| s6 | No data | 0 | No data |
| SysVinit | No data | 0 | No data |
| BusyBox init | No data | 0 | No data |
| GNU Shepherd | No data | 0 | No data |

The size results compare two Rynit build profiles only. They do not establish that Rynit is smaller or faster than another init system. No boot time, service latency, RSS, or PSS was measured for those builds. See the [current binary-size report](benchmarks/results/current-binary-size-r2/README.md), [historical matched compiler report](benchmarks/results/compiler-lto-r1/README.md), and [compiler profile details](docs/compiler-profiles.md).

### Older init-manager memory results

These older 30-pair console comparisons used Rynit `0.1.0-54`. They show each startup manager's share of RAM when test services were ready. The values use PSS, which divides shared memory between the processes using it; smaller numbers mean a smaller RAM share. Values are in MiB and rounded to two decimal places. These historical results do not describe Rynit `1.0.0`.

| Other init system | Rynit manager RAM (MiB) | Other manager RAM (MiB) | Full report |
|---|---:|---:|---|
| Dinit | 1.57 | 2.82 | [Artix console](benchmarks/results/matched-dinit-current-source-r1/README.md) |
| s6 | 1.57 | 0.55 | [Artix console](benchmarks/results/matched-s6-current-source-r1/README.md) |
| runit | 1.57 | 0.64 | [Artix console](benchmarks/results/matched-runit-current-source-r1/README.md) |
| OpenRC | 1.57 | 0.29 | [Artix console](benchmarks/results/matched-openrc-current-source-r1/README.md) |
| systemd | 1.59 | 13.53 | [Arch root with Artix kernel](benchmarks/results/matched-systemd-current-source-r1/README.md) |

This table compares only the main startup manager's memory. The s6, runit, and OpenRC reports also give memory for all supervisor processes, including helpers. The systemd row uses an Arch root because Artix does not provide systemd as an init choice.

### Historical boot-speed context

These older KVM comparisons used Rynit `0.1.0-61`. Each row contains 30 matched boots. “Services ready” means the test's required services reported ready; “login prompt” means the console showed `login:`. Times are medians in milliseconds, and smaller means faster. The values are split into separate columns so each system's time is easy to compare. These are separate historical tests, not measurements of Rynit `1.0.0` or one shared ranking. Current speed runs remain 0/30 for every system.

| Other init system | Services ready: Rynit (ms) | Services ready: other system (ms) | Login prompt: Rynit (ms) | Login prompt: other system (ms) | Matched boots |
| --- | ---: | ---: | ---: | ---: | ---: |
| systemd | 9.649 | 222.992 | 2,480.451 | 2,688.393 | 30 |
| SysVinit | No result | No result | No result | No result | 0 |
| OpenRC | 753.432 | 1,601.481 | 5,131.065 | 6,172.398 | 30 |
| runit | 246.210 | 271.288 | 4,025.722 | 3,921.688 | 30 |
| s6 and s6-rc | 22.560 | 48.719 | 2,620.668 | 2,693.200 | 30 |
| Dinit | 24.157 | 76.828 | 2,979.413 | 3,214.657 | 30 |
| BusyBox init | No result | No result | No result | No result | 0 |
| GNU Shepherd | No result | No result | No result | No result | 0 |
| Finit | No result | No result | No result | No result | 0 |

The detailed report includes average times, fastest and slowest runs, how much results varied, and uncertainty ranges. It also records why SysVinit and GNU Shepherd could not be booted, the initial Rynit package-check failure and passing follow-up, and why current KVM timing is blocked. Times showing when 95% of boots finished are included where the older reports saved them; a 99% figure is omitted because 30 boots are too few to estimate it well. TCG functional boot durations are not used as performance results.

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

The current split PKGBUILD produces package revision `1.0.0-2`. Its Artix
build, package check, install, serial smoke boot, and Dinit recovery boot are
recorded in the [package validation report](docs/package-validation-1.0.0-2.md).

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
