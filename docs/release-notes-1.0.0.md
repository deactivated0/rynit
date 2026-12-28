# Rynit 1.0.0

**Release date:** 2026-12-26  
**License:** MIT  
**Primary platform:** Artix Linux x86_64

Rynit 1.0.0 is the first stable release of the independent Rust Linux init and service manager. It includes PID 1 supervision, dependency-aware service startup, service and user management tools, logging, boot analysis, Artix service integration, migration tools, optional systemctl command translation, and optional gaming workload management.

## Release artifacts

- Seven Artix packages (`rynit`, `rynit-tools`, `rynit-services`, `rynit-artix`, `rynit-compat`, `rynit-gaming`, and `rynit-migrate`) and portable x86_64 executables were built for this release. Prebuilt archives, checksum files, VM images, and serial traces are excluded from the source repository; the PKGBUILDs and reproducible lab commands remain available here.
- The validated Artix VM image is a linked QCOW2 overlay and requires its original backing image. VM images are not included in the source repository.

## Artix package revision 1.0.0-2

The split core PKGBUILD is at revision `1.0.0-2`. It carries the native
`rynctl cat --redact` option and the corresponding shell completions. All
three core packages built and passed their package check in an Artix guest;
the packages installed successfully, Rynit reached the smoke target and
serial login, and the preserved Dinit entry reached recovery login. These VM
checks used TCG and are functional evidence only. See the
[package validation report](package-validation-1.0.0-2.md) for the pinned
image, commands, and archive checksums.

## Validation

The packages were built and installed in a disposable Artix x86_64 guest using QEMU TCG. The package checks completed successfully. The same release image then passed these functional checks:

- `test smoke`: Rynit reached `smoke.target` and a serial login prompt, then powered off cleanly with the root filesystem read-only and no managed mounts left.
- `test delegation`: a non-root service created and used a delegated cgroup, remained tracked through PID 1 re-execution, and stopped with its empty delegated subtree removed.
- `test desktop`: the authenticated headless labwc session reached desktop readiness with D-Bus, PipeWire, WirePlumber, and the policy agent, then logged out and shut down cleanly.
- `test dinit`: the preserved Dinit boot entry reached its serial login prompt.

The host workspace formatting check, workspace test suite, strict Clippy run, and QEMU lab harness tests passed. The delegation fixture's first run exposed a test assertion that used file size on the virtual `cgroup.procs` file. The fixture now reads its contents, and the delegation test passed on rerun; the failure was in the test assertion, not in service delegation.

KVM was unavailable, so the VM validation used TCG. These checks establish functionality only. They are not boot benchmarks or competitive measurements. No GPU test, GPU passthrough, physical deployment, or gaming performance claim is included.

## Supported scope and limits

- `Delegate=yes` is opt-in for system services. It requires cgroup v2 support for bounded delegation and exposes CPU, I/O, memory, and process controllers with a depth limit of four and a descendant limit of sixteen.
- Full process-tree containment requires unified cgroup v2. The process-group fallback cannot contain a descendant that creates another session.
- Filesystem operations such as configuration reads and shutdown synchronization can wait on a stalled filesystem.
- The optional `systemctl` executable translates its documented supported commands. Rynit does not implement the systemd manager D-Bus API and does not claim full systemd unit compatibility. Migration reports unsupported directives for review.
- The desktop validation uses a headless guest fixture. It does not test Radeon hardware, GPU passthrough, or physical gaming performance.

See the [installation and recovery guide](installation.md), [unit reference](units.md), [security notes](security.md), and [supported CLI reference](rynctl.md) for operational details.
