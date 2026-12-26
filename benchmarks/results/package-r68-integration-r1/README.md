# Artix package and integration checkpoint

Date: 2026-12-19  
Scope: Artix package build/install, unit semantics, PID 1 re-execution, desktop readiness, package downgrade/recovery, and upgrade. This is functional validation, not a competitive boot benchmark or production-readiness claim.

## Build and package checks

The packages were rebuilt inside the Artix VM from the working source tree using:

```sh
python3 vm/lab.py --timeout 900 --verbose deploy \
  --build-in-guest --with-extras all --linked \
  --base vm/state/artix-execstop-r2.qcow2 \
  --output vm/state/artix-execstop-r3.qcow2
```

The build exported all seven split packages to `vm/state/packages/artix-execstop-r3/`. Core, compatibility, migration, and gaming package checks passed 297 tests in total: 250 core, 5 compatibility, 19 migration, and 23 gaming tests. Artix service packaging is declarative and had no package-local Rust test binary. The full in-guest build and test trace is `artix-execstop-r3-deploy.serial`; the deploy report is `artix-execstop-r3-deploy.json`. Package and image SHA-256 values are in `PACKAGE-SHA256SUMS` and `IMAGE-SHA256SUMS`.

## Guest results

All successful guest checks exited QEMU with status 0 and cleanly shut down where the test requests shutdown:

- Current `0.1.0-68` package smoke, including PID 1 `daemon-reexec`: `r5 report`, `serial trace`.
- Type semantics, including default and retained oneshots, stop hooks, and main-PID handling: `report`, `serial trace`.
- Graph cache fresh, stale, and corrupted-cache recovery, including `Before=` ordering: `fresh`, `stale`, `corrupt`.
- Dinit recovery on the current package image: `report`, `serial trace`.
- Current `0.1.0-68` desktop login and Wayland readiness: `report`, `serial trace`. The emulated desktop reached its validated readiness marker 21.303 seconds after VM start; this is a VM functional timing, not a physical desktop or comparative boot result.
- Current `0.1.0-68` desktop PID 1 re-execution preserved PID 1, the user manager, D-Bus, Labwc, PipeWire, WirePlumber, elogind, udevd, and six system-service process identities: `report`, `serial trace`.
- Downgrade from `0.1.0-68` to the immediately previous compatible `0.1.0-67` package set reached authenticated login and retained Dinit recovery: `interactive report`, `Dinit report`, `deploy report`. A separate `0.1.0-66` downgrade is not counted as a supported rollback: its Dinit entry reached login, but its Rynit interactive target failed and its older re-exec validator refused the newer completed-oneshot snapshot. Evidence: `0.1.0-66 Dinit`, `interactive attempt`, `original smoke refusal`.
- Upgrading the `0.1.0-67` rollback image to `0.1.0-68` completed package installation and version checks. A smoke attempt on the first upgraded overlay failed at the stop-state assertion (`line=160`); the diagnostic fixture rerun passed. The failure is retained rather than counted as success: `failed attempt`, `passing diagnostic rerun`, `serial trace`.

The final integration harness run passed 125 tests; its output is `gate3-current-python-harness-20261219.txt`. `cargo fmt --check` and shell syntax checks passed. The all-features workspace tests and strict Clippy also passed serially earlier in this checkpoint; see `workspace test log` and `Clippy log`.

## Failure and scope notes

The first upgraded-image smoke failure did not capture the observed unit state, so its cause is not established. A later run with state diagnostics completed. One additional repeat was stopped during the harness's full raw-disk extraction before QEMU started; it produced no test result and is excluded.

No GPU gaming test, GPU passthrough, or physical game benchmark ran. Gaming package unit tests and earlier cgroup/GameMode lifecycle checks are not evidence of FPS or frame-time benefit. No competitive performance claim is made from these functional tests.

Gate 3 remains open for the broader source-to-requirements integration audit and release documentation. Gate 4 still requires current-source competitive measurements and remaining profiles; Gate 5 still requires a fresh release-candidate freeze and its selected validation matrix.
