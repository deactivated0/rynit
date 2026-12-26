# Artix re-exec with a forking daemon and notify watchdog

## Scope

This QEMU/KVM test extends the PID 1 `execve` handoff to a settled `Type=forking` daemon whose PID-file adoption has completed. It runs that service concurrently with `Type=exec`, `Type=simple`, and `Type=notify` with `WatchdogSec=2s`. It is functional validation, not a boot-speed comparison.

## Implementation

Before re-exec, Rynit requires a running forking unit to have completed PID-file adoption: the launcher handoff object must be gone, the main PID must have a live pidfd, the process must belong to its service cgroup, and its two log-reader sources must match the service. The replacement verifies the pidfd and cgroup event descriptor against the same PID and path. It restores the daemon without marking it as owner of the launcher's process group, so process-group signaling cannot target an unrelated group. A forking unit must have a PIDFile; other unit kinds must not.

## Results

The Artix guest package build validated 131 service units and 101 ordering edges. The package check passed 142 core tests and its related in-guest test targets (including 36 supervisor integration tests).

The four-service re-exec boot reported:

- PID 1 retained start time 13.
- `Type=exec`: PID 244, start time 204, unchanged.
- `Type=simple`: PID 242, start time 204, unchanged.
- `Type=notify`: PID 240, start time 203, unchanged. Its post-re-exec notification arrived once and the restored watchdog deadline expired as expected.
- `Type=forking`: adopted daemon PID 243, start time 204, unchanged.
- Shutdown was not forced, root was read-only, no managed mounts remained, and QEMU exited 0. Target readiness was 48 ms in this test boot; this is not a benchmark result.

The standalone forking regression scenario also passed double-fork readiness and PID 1 adoption, unprivileged credential checks, restart and cgroup cleanup, graceful TERM, and rejection of foreign, stale, symlink, and FIFO PID files. It shut down cleanly with QEMU status 0. On the same package image, the existing simple-service re-exec and injected `execve`-failure rollback scenarios also passed; the latter verified that the old manager remained responsive and retained its service/log state.

The same package image booted the Dinit recovery entry to console login in 5,622 ms; QEMU exited 0. This includes GRUB selection and is not comparable to the Rynit test boot timing.

The saved three-package archive set was then installed with `deploy --install-packages` over the persistent `vm/state/artix.reexec-notify-r1.qcow2` base. The deploy QEMU run exited 0 and the linked output passed `qemu-img check`. On that package-reproduction image, the four-service re-exec test passed again (PID 1 init 46 ms, target ready 74 ms), Dinit reached console login at 7,981 ms, and the standalone forking scenario passed; all three test QEMU runs exited 0. These timings are individual functional checks, not performance samples. The package-reproduction traces are included in `raw/`.

## Checks

- Host `cargo test --locked --workspace --all-targets --features rynit/vm-reexec-test --target-dir /tmp/rynit-watchdog-target -j 2`: passed, including 142 Rynit core tests.
- In-guest Artix PKGBUILD check: passed, including the same 142 core tests.
- Strict workspace Clippy with warnings denied: passed.
- `cargo fmt --all -- --check`, `git diff --check`, and shell syntax checks: passed.
- `PYTHONPATH=vm PYTHONDONTWRITEBYTECODE=1 python -m unittest -q test_lab`: all 52 tests passed.
- Four-service `reexec-notify`, simple-service re-exec, injected `execve`-failure recovery, standalone `forking`, and Dinit recovery QEMU tests: passed, all with QEMU status 0.
- The saved package archives reproduced the four-service re-exec, Dinit recovery, and standalone forking results when installed over the persistent Artix base.
- No GPU test or passthrough was performed.

## Reproduction

The run used Artix Linux x86_64, 8 GiB RAM, 6 vCPUs, KVM acceleration, host CPU exposure, and VirtIO storage/network. Test images remained in `/tmp`; only the package archives and raw serial/JSON evidence were copied to Games2.

From the repository root, stage the saved feature-gated packages over the persistent notify-reexec Artix base, then run the four-service handoff, Dinit recovery, and existing forking scenario:

```bash
mkdir -p /tmp/rynit-lab-state
export RYNIT_LAB_STATE=/tmp/rynit-lab-state
python vm/lab.py --memory 8192 --cpus 6 --timeout 1800 deploy \
  --install-packages packaging/artifacts/2026-12-14-reexec-forking-watchdog-r1 \
  --linked --base vm/state/artix.reexec-notify-r1.qcow2 \
  --output /tmp/rynit-lab-state/artix.reexec-forking-watchdog.qcow2
python vm/lab.py --memory 8192 --cpus 6 --timeout 120 test reexec-notify \
  --image /tmp/rynit-lab-state/artix.reexec-forking-watchdog.qcow2
python vm/lab.py --memory 8192 --cpus 6 --timeout 120 test dinit \
  --image /tmp/rynit-lab-state/artix.reexec-forking-watchdog.qcow2
python vm/lab.py --memory 8192 --cpus 6 --timeout 180 test forking \
  --image /tmp/rynit-lab-state/artix.reexec-forking-watchdog.qcow2
```

The package build is test-feature gated. Keep this artifact set isolated to VM validation.
