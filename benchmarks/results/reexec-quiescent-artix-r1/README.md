# Quiescent PID 1 re-execution: Artix QEMU check

**Result:** package build, active-state refusal, smoke shutdown, and Dinit recovery passed. A successful `execve` and restore have not yet been demonstrated in QEMU.

The current source built and installed the split `rynit`, `rynit-tools`, and `rynit-services` packages in the disposable Artix guest. The base image was `vm/state/artix.rynit.qcow2`; the linked output image was temporary under `/tmp` and is not retained. The package build ran the workspace `makepkg check()` phase. The deployed image passed `qemu-img check`.

The smoke run reached `smoke.target` 254 ms after manager entry (13 ms reported for manager initialization). It requested `rynctl daemon-reexec` while `hostname.service`, `serial-getty.service`, and `smoke-driver.service` were active. Rynit refused the request, the smoke script confirmed the refusal and then confirmed the manager still answered `is-active`. Shutdown was not forced, root was read-only, and no managed mounts remained. This verifies the refusal path and manager continuity; it does **not** verify successful exec/restore.

The same installed package image also booted its Dinit recovery environment successfully. These were functional checks, not repeated timing comparisons. The smoke and Dinit serial-login measurements are therefore not compared as a performance result.

## Checks

- `cargo test --workspace`: 225 tests passed in the package build check.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed.
- `cargo fmt --all -- --check`: passed.
- `bash tests/shell-completions.sh`: passed.
- VM harness: 44 tests passed.
- Artix package build/deploy, smoke, and Dinit recovery: QEMU status 0.
- No GPU test or GPU passthrough was run.

## Reproduction

Run from the repository root:

```bash
RYNIT_LAB_STATE=/tmp/rynit-lab-state \
CARGO_TARGET_DIR=/tmp/rynit-reexec-target \
PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
python3 vm/lab.py --memory 4096 --cpus 4 --timeout 1800 deploy \
  --build-in-guest --linked \
  --base vm/state/artix.rynit.qcow2 \
  --output /tmp/rynit-lab-state/artix-reexec.qcow2

RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
python3 vm/lab.py --memory 4096 --cpus 4 --timeout 900 test smoke \
  --image /tmp/rynit-lab-state/artix-reexec.qcow2

RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
python3 vm/lab.py --memory 4096 --cpus 4 --timeout 900 test dinit \
  --image /tmp/rynit-lab-state/artix-reexec.qcow2
```

The raw JSON, serial logs, boot graph, and checksums are in `raw/`. The package archives built in the guest are preserved in `packaging/artifacts/2026-12-14-reexec-quiescent-r1/`. The log contains one nonfatal `mount: /: mount point is busy` message during deployment root synchronization; the deploy completion marker, QEMU exit status, package install, smoke boot, and Dinit boot all succeeded.

## Remaining re-execution gates

The current manager accepts only stable unit states with no live service or hook processes and no unrepresented descriptors or pending jobs. Next validation must prove a successful same-PID exec/restore on a manager in that quiescent subset. Extending the feature to running services requires preserving pidfds, cgroups, log readers, activation descriptors, deadlines, and storage workers, with failure-injection coverage for replacement startup and rollback. See [the re-execution design](../../../docs/reexec.md).
