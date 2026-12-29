# Artix all-package TCG validation

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This report records functional validation of the current Rynit source and every Artix package target. It is not a boot benchmark.

## Configuration

- Source commit: `a4a4b7b`
- Guest: Artix Linux x86_64, kernel `7.3.10-artix1-1`
- QEMU acceleration: TCG, 4 vCPUs, 4096 MiB guest memory
- Base: `vm/state/artix.release.qcow2`; disposable linked overlay and all build output stayed under Games2 `vm/state`
- Rust: `1.101.0`; LLVM runtime: `23.1.7-4`
- No KVM performance sample, game launch, GPU test, or GPU passthrough was used.

The test-fixture executables (`lab-fixture`, `schedule-work`, and `pam-session`) built with Cargo's `dev` profile in 4m36s. They are functional test helpers, so release LTO does not improve the tested product. When a comparison guest is staged, `compare-boot` remains a release build because it contributes to timing instrumentation.

## Results

| Package check | Rust tests passed | Failed |
| --- | ---: | ---: |
| Core `rynit` workspace package | 339 | 0 |
| `rynit-compat` | 5 | 0 |
| `rynit-migrate` | 22 | 0 |
| `rynit-gaming` policy/launcher package | 24 | 0 |
| **Total Rust tests** | **390** | **0** |

Shell completion checks passed. The `rynit-artix` package checks passed, and `rynalyze verify` accepted 150 units with 125 ordering edges. The guest built and installed all seven split package archives: `rynit`, `rynit-tools`, `rynit-services`, `rynit-compat`, `rynit-migrate`, `rynit-gaming`, and `rynit-artix`.

The deploy marker arrived after 2,301,976.9 ms (38m22.0s); QEMU exited with status 0. `qemu-img check` reported no image errors. The report does not use that provisioning duration as a boot time.

## Post-install boot checks

The same saved overlay was then used for three independent TCG functional boots:

| Boot path | Readiness / console observations | End result | QEMU |
| --- | --- | --- | ---: |
| Direct Rynit PID 1 with `smoke.target` | PID 1 initialized at 442 ms; target ready at 1,505 ms; serial login at 21,015 ms | 43,524 ms; unforced, root read-only, zero managed mounts | 0 |
| Default GRUB entry, Rynit | `default.target` ready at 1,347 ms; serial login at 30,991 ms | Stopped after login capture | 0 |
| GRUB Dinit recovery entry | `DINIT_RECOVERY_READY` at 36,936 ms; serial login at 38,117 ms | Stopped after login capture | 0 |
| Rynit `interactive-lab.target` | Login prompt at 20,102 ms; invalid login denied at 29,689 ms; test user authenticated at 32,373 ms; shell command at 32,492 ms | User logged out at 33,671 ms | 0 |

These are TCG timings from different functional paths and workloads. They are not comparable performance samples and do not fill the init-system timing matrix. The direct Rynit smoke boot checked the installed PID 1, service and CLI behavior, analyzer commands, daemon re-execution, second-signal handling, and orderly shutdown. The interactive test checked PAM/elogind login, environment, shell command, and logout. No desktop session, game, GPU test, or passthrough was used.

## Headless desktop integration check

The deployed Artix guest then passed the Rynit `desktop` scenario under QEMU TCG (4 vCPUs, 4096 MiB). It authenticated a disposable PAM/elogind user, started a private D-Bus session and labwc Wayland compositor, verified the desktop probes, and exercised PipeWire, WirePlumber, and the polkit agent. The user session logged out; QEMU exited with status 0. The test reported no error.

During offline package installation, Artix's udev reload hook logged `Failed to connect to udev via varlink: Connection refused` because the install root was not running udev. Pacman continued through its remaining hooks, and the subsequent boot and desktop integration test passed.

| Diagnostic | Result |
| --- | ---: |
| PID 1 manager initialization | 501 ms |
| system target ready | 11,100 ms |
| serial login prompt | 18,395 ms |
| desktop ready marker | 51,895 ms |
| desktop manager ready within user session | 619 ms |
| desktop teardown | 66 ms |
| sampled Rynit RSS / PSS | 3,580 / 1,115 KiB |
| sampled desktop process group RSS / PSS | 88,132 / 55,179 KiB |
| QEMU exit | 0 |

The timestamps are from a TCG functional run and are not boot or desktop performance measurements. The process memory values are one point-in-time sample of the listed desktop process group, not aggregate guest memory. This check used emulated headless display devices only; there was no physical GPU, passthrough, game launch, or GPU benchmark. The serial trace, generated QCOW2 image, and per-run JSON remain in ignored local Games2 VM state and are not included in Git.

At final cleanup, after `sync`, the guest's attempt to remount `/` read-only reported `mount point is busy`. The existing build-in-guest path emitted `RYNIT_DEPLOY_ROOT_SYNCED_RW`, continued to `RYNIT_DEPLOY_COMPLETE`, and powered off. This is a provisioning fallback, not evidence of a Rynit-managed shutdown test. The saved overlay passed the separate QCOW2 integrity check.

## Reproduction

Run from the repository root with the Games2 VM state mounted:

```sh
RYNIT_LAB_STATE=vm/state \
RYNIT_LAB_ACCEL=tcg \
python3 vm/lab.py --memory 4096 --cpus 4 --timeout 3600 deploy \
  --build-in-guest --with-extras all --linked \
  --base vm/state/artix.release.qcow2 \
  --output vm/state/artix-current-workspace-tests-20261229-tcg-helper-profile.qcow2
```

The raw serial trace, QCOW2 image, and package archives remain in ignored local `vm/state` storage on Games2; they are not included in this repository. TCG validates behavior only and cannot populate the Linux init timing table.
