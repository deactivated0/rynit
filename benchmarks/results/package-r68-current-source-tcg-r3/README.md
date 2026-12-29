# Current-source Artix package and boot validation (r3)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Date: 2026-12-20  
Scope: verify the final core and migration PKGBUILD linker/test-profile settings, install the seven-package Rynit set, and boot-test the resulting Artix image. This is functional TCG validation, not a competitive performance benchmark or a production-readiness claim.

## Build and package checks

The package build ran inside the disposable Artix guest with QEMU TCG. It used the previously validated seven-package image as a linked base and rebuilt the core package plus `rynit-migrate` with the final BFD linker settings. These were the two PKGBUILDs changed after the preceding full optional-package build. The other optional package scripts were unchanged since that seven-package build.

The core `makepkg check()` passed 250 tests and shell-completion checks. The final `rynit-migrate` package check passed 19 tests. The preceding full build passed 250 core, 5 compatibility, 19 migration, and 23 gaming tests (297 total); the declarative Artix integration package has no Rust test binary. The r3 guest installed the core and migration rebuilds together with all seven package archives.

The deployed overlay passed `qemu-img check`. It is a 12 GiB virtual QCOW2 linked to the prior validated image; the r3 overlay is about 640 MiB on disk. The guest emitted a busy-root remount warning during deployment, then reported `RYNIT_DEPLOY_ROOT_SYNCED_RW` and `RYNIT_DEPLOY_COMPLETE` and powered off. Package test and deploy output is in `deploy serial trace`. The rerun of the VM and benchmark Python suites, formatting, Python compilation, and shell syntax checks is in `checks log`.

## Boot results

Every run below used the exact r3 image, a disposable VM snapshot, QEMU TCG, and the emulated headless Bochs display where relevant. All returned QEMU status 0.

| Check | Result |
|---|---|
| Rynit smoke | `smoke.target` ready in 1,468 ms; orderly shutdown, root read-only, no managed mounts (JSON) |
| Artix target | `artix-lab.target` ready in 672 ms; orderly shutdown, root read-only, no managed mounts (JSON) |
| Dinit recovery | Reached the recovery login; QEMU exited 0 (JSON) |
| SDDM desktop | SDDM, Xorg, user manager, and session 1 were present; 13,305 KiB SDDM PSS; orderly shutdown (JSON) |
| Desktop re-exec | Desktop session survived PID 1 re-exec; eight system-service process identities were preserved; orderly shutdown (JSON) |
| Unit types | Type/oneshot semantics scenario passed and shut down cleanly (JSON) |
| Dependency cache | Fresh, stale, and corrupt cache scenarios all emitted their completion markers and shut down cleanly (fresh, stale, corrupt) |
| Persistent logging | Both boots passed live forwarding, writer-crash restart, torn-tail repair, read-only archive failure, tmpfs ENOSPC, full-root ENOSPC recovery, and prior-boot history checks (first boot, second boot) |
| Migration tools | Dinit and systemd migration integration scenarios passed and shut down cleanly (Dinit, systemd) |
| Activation and conditions | Native activation, `ConditionPathExists`, and ordered `EnvironmentFile` scenarios passed (activation, conditions, environment files) |
| Sockets and restart policy | Socket activation, restart policy under eight-unit memory pressure, and restart delay passed; the storm check recorded a responsive manager and stable PID 1 (socket, restart policy, restart delay) |
| Systemd service adapters | `sd_listen_fds` socket activation and `sd_notify` readiness/watchdog scenarios passed (socket adapter, notification adapter) |
| Service isolation | Capability-bounding (including the limited-capability phase), seccomp, and namespace scenarios passed (capability test, limited phase, seccomp, namespace) |

The display checks exercise service and session readiness with virtual graphics. They do not test rendered output, a physical GPU, GPU passthrough, games, or game performance. TCG timing values are diagnostic only and are excluded from all init-system comparisons.

The first stale-cache run printed its success marker immediately after the getty login prompt, so the harness missed it despite the guest completing the scenario and powering off. String success-marker parsing now recognizes exact prompt-prefixed markers and unterminated prompt tails and records both login and success timestamps; unit regressions cover both cases, and the full fresh/stale/corrupt graph test then passed. The first full-root logging attempt also found a fixture-state mismatch: the test checked a completed oneshot as active. The fixture now opts into `RemainAfterExit=yes`; both logging boots passed afterward.

## Scope and limitations

- The full seven-package build and the final core/migration rebuild both completed inside Artix. The final r3 image contains all seven expected package archives.
- Current repository checks passed: `cargo check --workspace --all-targets --all-features`, strict `cargo clippy --workspace --all-targets --all-features -- -D warnings`, 159 VM harness tests, 82 benchmark harness tests, `cargo fmt --all -- --check`, Python `compileall`, and syntax checks for the guest builder, logging fixture, and all five Artix PKGBUILDs. The KVM preflight tests cover denial, TCG bypass, and refusal before serial-log creation; marker parser regressions cover success markers on and after the login prompt, including an unterminated serial tail.
- A direct `supervise()` probe with a KVM-requesting QEMU command returned the expected `/dev/kvm` access error and did not create a serial log. No QEMU process was started and no host setting was changed.
- Host `/dev/kvm` access is still unavailable to this unprivileged session. Host permissions and configuration were not changed. A current-source 30-pair benchmark was not run; prior KVM benchmark results remain tied to their recorded source revisions.
- A host `cargo test --workspace --all-features` attempt stops because the host `cc` linker driver is unavailable. A local Rust LLD fallback did not produce runnable build scripts, so no host Rust test result is claimed. The successful `cargo check` above type-checks all targets and features but does not replace linked Rust tests; guest package checks above compile and test the packaged workspace with the Artix toolchain.
- The prior full optional-package build logged `libfakeroot internal error: payload not recognized!` after creating the compatibility and migration packages. `makepkg` completed, the packages passed guest integrity checks and installation, and the final migration rebuild emitted no such line. The compatibility package warning remains unexplained.
- No GPU gaming test or GPU passthrough was performed, as requested.

## Checksums

Image and package SHA-256 digests are in `IMAGE-SHA256SUMS` and `PACKAGE-SHA256SUMS`. The image checksum covers the linked QCOW2 overlay file; the backing image remains a separate artifact and is named by `qemu-img info`.
