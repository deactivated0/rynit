# Rynit — Rust Linux Init System and Service Manager

**Maximum performance. Minimal overhead.**

Rynit is an independent, performance-focused **Linux init system written in Rust**. It runs as PID 1, supervises Linux services with process and cgroup facilities, and provides a systemd-style management CLI (`rynctl`), structured logging (`rynlog`), and boot analysis (`rynalyze`). Rynit targets Artix Linux x86_64 and keeps gaming workload management outside the critical PID 1 path.

**Rynit 1.0.0** is the first stable release for Artix Linux x86_64. The release packages and portable binaries are built from the same source version. Functional validation uses a disposable Artix guest under QEMU TCG when KVM is unavailable; TCG results establish functionality, not speed. The release has no new competitive benchmark claims.

## Features

- Single-threaded, event-driven PID 1 using `epoll`, `signalfd`, `timerfd`, pidfds, and child reaping.
- Dependency-aware parallel service startup, readiness tracking, startup deadlines, watchdogs, restart limits, and reverse-order shutdown.
- Service, exec, forking, oneshot, notification, socket, timer, path, mount, automount, swap, crypt, target, and user-manager workflows.
- Cgroup v2 process containment, CPU and I/O weights, memory limits, task limits, and bounded `Delegate=yes` subtrees for service-managed workloads.
- Transactional configuration reloads and validated compiled unit graphs with safe text-configuration fallback.
- Authenticated Unix-socket control, service logs, persistent log history, and event-driven log following.
- Artix service profiles for udev, D-Bus, elogind, seatd, NetworkManager, PipeWire, WirePlumber, labwc, and display managers.
- Optional gaming workload management through cgroups, with per-launch policy restoration and no continuous inactive polling.
- Optional `systemctl` command translation and reviewed migration from supported Dinit and systemd unit definitions.

Rynit does not implement the systemd manager D-Bus API or claim full systemd unit compatibility. The migration utility rejects unsupported directives and reports what needs review. The optional compatibility package installs its translator separately and does not replace the host's `systemctl` command.

## Commands

```sh
rynctl status
rynctl status nginx.service
rynctl start nginx
rynctl enable --now nginx
rynctl restart nginx
rynctl list-units --all
rynctl daemon-reload
rynctl reboot

rynlog -u nginx.service
rynlog -f
rynlog -b -1 --json

rynalyze time
rynalyze critical-chain
rynalyze verify
rynalyze graph
```

See the [rynctl reference](docs/rynctl.md), [unit reference](docs/units.md), [logging guide](docs/logging.md), and [analyzer guide](docs/performance-analysis.md) for supported options and exact behavior.

## Build and install on Artix Linux

The Artix PKGBUILDs, service package, desktop integrations, and optional compatibility and gaming packages are in [`packaging/artix/`](packaging/artix/). Build the core package set from a clean checkout:

```sh
cp packaging/artix/PKGBUILD PKGBUILD
makepkg -si
```

Optional packages are `rynit-artix`, `rynit-compat`, `rynit-gaming`, and `rynit-migrate`; each has its own PKGBUILD under [`packaging/artix/`](packaging/artix/). Built package archives are not stored in the source repository. Rynit has no mandatory systemd dependency.

The portable x86_64 build includes `rynit`, `rynctl`, `rynlog`, `rynlogd`, `rynalyze`, the optional `systemctl` translator, migration and gaming tools, and their helper executables.

## Build from source

```sh
cargo build --locked --release --workspace
cargo test --locked --workspace
```

Workspace tests also build the PAM fixture. Install your distribution's PAM
development files so the linker can find `libpam`. The optional `pgo-dump`
feature uses Rust's LLVM profiling runtime, so enable profile generation for an
all-features test run:

```sh
mkdir -p target/test-profiles
RUSTFLAGS="-C profile-generate=$PWD/target/test-profiles" \
  cargo test --locked --workspace --all-features
```

For the portable x86_64 release profile, including the workspace's optimized release settings:

```sh
./scripts/build.sh portable --workspace
```

The optional `zen2` profile uses `-C target-cpu=znver2`; portable packages do not require Ryzen-specific instructions. Build settings are documented in [compiler profiles](docs/compiler-profiles.md).

## Isolated Artix VM

The QEMU lab provisions an isolated Artix Linux x86_64 guest and keeps VM images, Cargo caches, and temporary files under its configured state directory. VM package and boot changes happen inside the guest. The lab retains a Dinit recovery entry and does not change the physical host's init or bootloader.

Release QCOW2 images and serial traces are local lab artifacts and are intentionally excluded from this source repository. A linked QCOW2 overlay requires its backing image; keep both together.

```sh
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
```

Use `RYNIT_LAB_ACCEL=kvm` when the account can access `/dev/kvm`. The runner refuses VM state that resolves outside its configured workspace.

## Linux init and boot benchmarks

The [`benchmarks/`](benchmarks/) directory contains the benchmark harness, analysis scripts, historical result reports, and SVG charts for boot scheduling, service readiness, shutdown, process launch, memory use, and supervisor comparisons. Every result is scoped to its dated source version, guest image, hardware, and workload. Historical comparisons are not results for Rynit 1.0.0. This release makes no claim that Rynit is faster than Dinit, s6, runit, OpenRC, or systemd. Raw VM images, serial logs, and generated build artifacts are excluded from the GitHub source upload.

## Security and platform limits

System IPC authenticates root peers with kernel credentials. Unit files and caches are bounded and validated. Service capabilities, seccomp, namespaces, resource limits, and delegated cgroups are opt-in and fail closed when requested kernel support is missing.

Full process-tree containment requires a unified cgroup v2 hierarchy. Without it, the process-group fallback cannot contain a descendant that creates another session. Filesystem operations such as configuration reads, state synchronization, or shutdown can wait on a stalled filesystem. See the [threat model](docs/security.md) and [recovery guide](docs/installation.md).

## Documentation

- [Architecture](docs/architecture.md)
- [Installation and recovery](docs/installation.md)
- [Artix integration](docs/artix-foundation.md)
- [Desktop session](docs/desktop-session.md)
- [Gaming workload policy](docs/gaming.md)
- [Dinit and systemd migration](docs/units.md#migration-and-compatibility)
- [Release notes](docs/release-notes-1.0.0.md)
- [Benchmark methodology and historical results](benchmarks/README.md)

## License

Rynit is licensed under the [MIT License](LICENSE).
