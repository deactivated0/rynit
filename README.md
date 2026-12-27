# Rynit

**Independent Rust Linux init system and service manager, designed for all Linux distributions.**

Rynit is designed for Linux distributions across the spectrum, from Linux From Scratch and source-built systems to Arch, Debian, Ubuntu, Fedora, RHEL, Gentoo, NixOS, Void Linux, and more. The manager is built around Linux kernel interfaces and Rynit's own unit format, rather than a particular distribution's package manager.

Rynit can run as system PID 1 or as a per-user service manager. It supervises services, coordinates startup and shutdown, manages cgroups, and provides a control CLI, structured logging, and boot analysis tools.

**Portability is the project goal. Validation is narrower today.** Rynit 1.0.0 and its package integration have been validated on Artix Linux x86_64. Rynit targets all Linux distributions and systems. The init systems below are comparison targets for minimal console boots; each status distinguishes functional validation from performance measurement.

## Linux init systems and benchmark scope

| Init system | TCG functional boots | Valid KVM samples (PID 1 / service / login) | Boot-time statistics |
| --- | ---: | ---: | --- |
| systemd | 1 pass (Arch) | 0 / 0 / 0 | n=0; median, P95, 95% CI unavailable |
| SysVinit | 0; source build did not produce its expected init executable | 0 / 0 / 0 | n=0; no boot or timing |
| OpenRC | 1 pass (Artix) | 0 / 0 / 0 | n=0; median, P95, 95% CI unavailable |
| runit | 1 pass (Artix) | 0 / 0 / 0 | n=0; median, P95, 95% CI unavailable |
| s6 and s6-rc | 1 pass (Artix) | 0 / 0 / 0 | n=0; median, P95, 95% CI unavailable |
| dinit | 1 pass (Artix) | 0 / 0 / 0 | n=0; median, P95, 95% CI unavailable |
| BusyBox init | 1 pass (Arch) | 0 / 0 / 0 | n=0; median, P95, 95% CI unavailable |
| GNU Shepherd | 0; source fixture build blocked | 0 / 0 / 0 | n=0; no boot or timing |
| Finit | 2 passes (Arch; Finit 4.17) | 0 / 0 / 0 | n=0; median, P95, 95% CI unavailable |
| Rynit | 1 pass (legacy `0.1.0-37`, Artix) | 0 / 0 / 0 | n=0; current 1.0.0 unmeasured |

A fair comparison needs equivalent minimal console service workloads, fixed VM resources, and the same boot-to-login milestone. KVM benchmark boots started: 0; target: 30 per system; valid samples: 0/30 each. The three milestone counts shown above are PID 1 readiness, essential-service readiness, and serial TTY login. Since each milestone has n=0, mean, minimum, maximum, median, P95, P99, standard deviation, and 95% confidence intervals are unavailable, not zero milliseconds. TCG was used only for functional checks; its timings are excluded. See the [scope report and detailed numeric summary](benchmarks/results/linux-init-console-scope-r1/README.md) and [machine-readable results](benchmarks/results/linux-init-console-scope-r1/performance-summary.json).

That report also separates older 30-pair KVM timing summaries for Rynit `0.1.0-61` against Dinit, OpenRC, runit, s6, and systemd. In those historical runs, median workload-ready times were 24.157 ms (Rynit) vs 76.828 ms (Dinit), 753.432 vs 1,601.481 ms (OpenRC), 246.210 vs 271.288 ms (runit), 22.560 vs 48.719 ms (s6), and 9.649 vs 222.992 ms (systemd). Median serial-login times were 2.979 vs 3.215 s, 5.131 vs 6.172 s, 4.026 vs 3.922 s, 2.621 vs 2.693 s, and 2.480 vs 2.688 s in the same order. These are historical medians, not measurements of Rynit `1.0.0`; the report gives mean, range, SD, P95 and paired intervals where archived, and does not combine rows into one ranking. SysVinit, BusyBox init, GNU Shepherd, and Finit have no valid speed sample in the current scope; Finit's new functional pass ran under TCG and contributes no timing.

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
- [Release notes](docs/release-notes-1.0.0.md)
- [Benchmark methodology and historical results](benchmarks/README.md)

## License

Rynit is licensed under the [MIT License](LICENSE).
