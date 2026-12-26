# Artix completed start-hook re-execution validation

## Scope

This functional QEMU/KVM run checks that PID 1 re-execution preserves completed `ExecStartPre` and `ExecStartPost` state. The primary `Type=exec` fixture creates one-time directories under `/run`; the test helper checks that both exist before and after re-exec. Since `mkdir` would fail if either hook ran twice, their continued presence together with an unchanged service PID and `/proc` start time verifies the hooks were not rerun. This does not support an in-flight hook process.

## Results

The Artix guest build ran the PKGBUILD check: 143 core tests, 36 manager integration tests, and 3 sleep CLI tests passed. It validated 131 service units and 101 ordering edges, then built the `rynit`, `rynit-services`, and `rynit-tools` packages. Host validation passed the locked workspace all-target suite with the `vm-reexec-test` feature, strict Clippy with warnings denied, format and diff checks, shell syntax checks, and all 52 VM harness tests.

On the feature-gated guest image, the four-service `reexec-notify` scenario passed:

- PID 1 retained start time 11.
- `Type=exec` retained PID 245 and start time 123; both completed hook markers remained present.
- `Type=simple` retained PID 242 and start time 119.
- `Type=notify` retained PID 239 and start time 119; its notification arrived once and the watchdog expired at the preserved deadline.
- The adopted `Type=forking` daemon retained PID 241 and start time 119.
- Each post-re-exec log marker appeared exactly once. Shutdown was not forced, root was read-only, no managed mounts remained, and QEMU exited 0.

The injected returned-`execve` failure also passed: the old manager retained its PID 1 start time, the active service PID/start time and log stream, and both hook markers. Shutdown was orderly and QEMU exited 0. Dinit recovery reached `DINIT_RECOVERY_READY` and the serial login prompt.

I then installed the saved packages over the persistent Artix base into a disposable linked QCOW2 image in `/tmp`. The package replay repeated the four-service handoff with all process identities unchanged, one notification, restored watchdog expiry, both hook markers preserved, clean shutdown, and QEMU status 0. Dinit recovery again reached the marker and login prompt. The package-replay deploy, re-exec, and Dinit boots all exited QEMU with status 0. Individual readiness values in the JSON files are functional-test observations, not benchmark samples.

## Reproduction

The environment used Artix Linux x86_64, KVM acceleration, 8 GiB RAM, 6 vCPUs, host CPU exposure, and VirtIO storage/network. The QEMU images remained in `/tmp`; only the three small package archives and raw evidence are stored in the repository on Games2.

From the repository root:

```bash
mkdir -p /tmp/rynit-lab-state
export RYNIT_LAB_STATE=/tmp/rynit-lab-state
python vm/lab.py --memory 8192 --cpus 6 --timeout 1800 deploy \
  --install-packages packaging/artifacts/2026-12-14-reexec-start-hooks-r1 \
  --linked --base vm/state/artix.reexec-notify-r1.qcow2 \
  --output /tmp/rynit-lab-state/artix.reexec-start-hooks-package-repro.qcow2
python vm/lab.py --memory 8192 --cpus 6 --timeout 120 test reexec-notify \
  --image /tmp/rynit-lab-state/artix.reexec-start-hooks-package-repro.qcow2
python vm/lab.py --memory 8192 --cpus 6 --timeout 120 test reexec-failure \
  --image /tmp/rynit-lab-state/artix.reexec-start-hooks-package-repro.qcow2
python vm/lab.py --memory 8192 --cpus 6 --timeout 120 test dinit \
  --image /tmp/rynit-lab-state/artix.reexec-start-hooks-package-repro.qcow2
```

The packages are unsigned, local, feature-gated VM test artifacts. Do not install them on the host. Verify the package hashes from their artifact directory with `sha256sum -c SHA256SUMS`. Raw serial logs and machine-readable run results are in `raw/`.

No GPU test or GPU passthrough was performed.
