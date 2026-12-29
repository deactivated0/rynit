# Rynit

**Independent Rust Linux init system and service manager, designed for all Linux distributions.**

Rynit is designed for Linux distributions across the spectrum, from Linux From Scratch and source-built systems to Arch, Debian, Ubuntu, Fedora, RHEL, Gentoo, NixOS, Void Linux, and more. The manager is built around Linux kernel interfaces and Rynit's own unit format, rather than a particular distribution's package manager.

Rynit can run as system PID 1 or as a per-user service manager. It supervises services, coordinates startup and shutdown, manages cgroups, and provides a control CLI, structured logging, and boot analysis tools.

**Portability is the project goal. Validation is narrower today.** Rynit 1.0.0 and its package integration have been validated on Artix Linux x86_64. Rynit targets all Linux distributions and systems. The init systems below are comparison targets for minimal console boots. A functional check asks whether a guest booted and reached its test markers; it does not measure speed. TCG is software emulation. KVM uses hardware acceleration and is required for the timing results in this comparison. See the [plain-language benchmark guide](benchmarks/reading-guide.md) for the terms used in the tables.

## Linux init systems and benchmark scope

| Init system | Functional check (software-emulated guest) | Valid timed boots (goal: 30) | Current speed result |
| --- | --- | ---: | --- |
| systemd | 1 guest reached the service-ready marker and login prompt (Arch) | 0 | Not measured |
| SysVinit | Not booted; source build did not produce the init program | 0 | Not measured |
| OpenRC | 1 guest reached the service-ready marker and login prompt (Artix) | 0 | Not measured |
| runit | 1 guest reached the service-ready marker and login prompt (Artix) | 0 | Not measured |
| s6 and s6-rc | 1 guest reached the service-ready marker and login prompt (Artix) | 0 | Not measured |
| Dinit | 1 guest reached the service-ready marker and login prompt (Artix) | 0 | Not measured |
| BusyBox init | 1 guest reached PID 1, service-ready, and login markers (Arch) | 0 | Not measured |
| GNU Shepherd | Not booted; source fixture could not be prepared | 0 | Not measured |
| Finit | 2 guests reached PID 1, service-ready, and login markers (Arch) | 0 | Not measured |
| Rynit | Latest recorded Artix package run (`b694941`, `1.0.0-3`) passed 361 Rust tests; smoke boot, login, Dinit recovery, and persistent-log checks passed. [Details](benchmarks/results/manager-large-graph-tcg-r1/README.md) | 0 | Not measured |

A fair speed comparison needs the same service workload, VM resources, and finish point. There are currently 0 valid hardware-accelerated KVM timing boots out of 30 planned for each system, so there is no current timing average or ranking. The four timing checkpoints are init startup, login-prompt appearance, essential services becoming ready, and serial login. See the [full scope report](benchmarks/results/linux-init-console-scope-r1/README.md) and [machine-readable results](benchmarks/results/linux-init-console-scope-r1/performance-summary.json).

### Phase-by-phase timing table

These six end-to-end phases are **Not measured** for every init system in the current scope. KVM access is unavailable to the benchmark account, and software-emulated TCG timings are excluded. Each phase has 0 valid timing boots. “PID 1” is the first user-space process, the init manager; the [benchmark guide](benchmarks/reading-guide.md) explains each start and finish point.

| Init system | Kernel starts → init starts | Init starts → `login:` prompt | Boot starts → `login:` prompt | `login:` prompt → shell prompt | `rynctl` command returns | Shutdown finishes |
|---|---|---|---|---|---|---|
| Rynit | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| Dinit | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| systemd (upstream) | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| Liberated systemd | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| OpenRC | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| runit | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| s6 | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| SysVinit | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| BusyBox init | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |
| GNU Shepherd | Not measured | Not measured | Not measured | Not measured | Not measured | Not measured |

### Binary size and resource snapshot

The latest Rynit size build used source commit `11b8d77` and measured stripped x86-64 PID 1 executables. “Stripped” means debug-only information was removed from the file. The compact profile was 20.1% smaller than the portable profile. Current comparable sizes for other init systems are unavailable. RSS and PSS are two ways to estimate RAM used by a running process; neither was measured in this current comparison.

| Init system / build | Init executable file size | Current timed boots | RAM used by init (RSS / PSS) |
|---|---:|---:|---|
| Rynit portable | 1,762,816 bytes | 0 | Not measured |
| Rynit compact | 1,408,432 bytes | 0 | Not measured |
| Dinit | Not measured | 0 | Not measured |
| systemd (upstream) | Not measured | 0 | Not measured |
| Liberated systemd | Not measured | 0 | Not measured |
| OpenRC | Not measured | 0 | Not measured |
| runit | Not measured | 0 | Not measured |
| s6 | Not measured | 0 | Not measured |
| SysVinit | Not measured | 0 | Not measured |
| BusyBox init | Not measured | 0 | Not measured |
| GNU Shepherd | Not measured | 0 | Not measured |

The size results compare two Rynit build profiles only. They do not establish that Rynit is smaller or faster than another init system. No boot time, service latency, RSS, or PSS was measured for those builds. See the [current binary-size report](benchmarks/results/current-binary-size-r2/README.md), [historical matched compiler report](benchmarks/results/compiler-lto-r1/README.md), and [compiler profile details](docs/compiler-profiles.md).

### Historical PID 1 memory context

The following 30-pair console comparisons used Rynit `0.1.0-54`. Each row shows how much RAM the init manager used when the test services were ready. PSS (KiB) shares memory pages proportionally between processes; smaller values mean less memory assigned to that process. Every comparison completed without failed boots. Dinit, s6, runit, and OpenRC use an Artix root. The systemd study uses an Arch root with the same Artix kernel. These values predate Rynit `1.0.0` and are not current-source measurements.

| Init system | Rynit init memory (PSS, KiB) | Other init memory (PSS, KiB) | Matched report |
|---|---:|---:|---|
| Dinit | 1,603 KiB | 2,890 KiB | [Artix console](benchmarks/results/matched-dinit-current-source-r1/README.md) |
| s6 | 1,604 KiB | 562 KiB | [Artix console](benchmarks/results/matched-s6-current-source-r1/README.md) |
| runit | 1,604 KiB | 652 KiB | [Artix console](benchmarks/results/matched-runit-current-source-r1/README.md) |
| OpenRC | 1,608 KiB | 292 KiB | [Artix console](benchmarks/results/matched-openrc-current-source-r1/README.md) |
| systemd | 1,631 KiB | 13,859.5 KiB | [Arch root with Artix kernel](benchmarks/results/matched-systemd-current-source-r1/README.md) |

This table compares PID 1 memory only. The s6, runit, and OpenRC reports also give aggregate supervisor PSS, which accounts for their additional processes. The systemd row uses an Arch root because Artix does not provide systemd as an init choice.

### Historical boot-speed context

The values below are medians in milliseconds from older 30-pair KVM comparisons of Rynit `0.1.0-61`. Each pair is shown as **Rynit / other init**, matching the detailed benchmark report. “Services ready” ends when the shared test workload reports completion; “login prompt” ends when the serial `login:` text appears. Lower time means that milestone happened sooner. Each row is a separate historical experiment, not a measurement of current Rynit `1.0.0` or a ranking across different guest distributions. Current-scope KVM samples remain 0/30 for every system.

| Init system | Services ready: Rynit / other init (ms) | Login prompt: Rynit / other init (ms) | Matched boot pairs |
| --- | ---: | ---: | ---: |
| systemd | 9.649 / 222.992 | 2,480.451 / 2,688.393 | 30 |
| SysVinit | unavailable | unavailable | 0 |
| OpenRC | 753.432 / 1,601.481 | 5,131.065 / 6,172.398 | 30 |
| runit | 246.210 / 271.288 | 4,025.722 / 3,921.688 | 30 |
| s6 and s6-rc | 22.560 / 48.719 | 2,620.668 / 2,693.200 | 30 |
| dinit | 24.157 / 76.828 | 2,979.413 / 3,214.657 | 30 |
| BusyBox init | unavailable | unavailable | 0 |
| GNU Shepherd | unavailable | unavailable | 0 |
| Finit | unavailable | unavailable | 0 |
| Rynit | varies by matched target | varies by matched target | 30 per comparison above |

The detailed report includes means, minima, maxima, sample standard deviations, P95 values where archived, and paired 95% median-rank intervals. P99 is omitted for these 30-sample runs under the benchmark's stated quantile policy. It also records why SysVinit and GNU Shepherd could not be booted, the initial Rynit package-check failure and passing follow-up, and why current KVM timing is blocked. TCG functional boot durations are not used as performance results.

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
