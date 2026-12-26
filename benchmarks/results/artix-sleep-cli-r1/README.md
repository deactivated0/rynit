# Artix suspend CLI package validation, r1

This report records the Artix guest validation of `rynctl suspend` and `rynctl hibernate` plus the interrupted-I/O test fixture fix. Package build and test execution occurred in QEMU; no privileged host configuration was changed. The VM uses a disposable QCOW2 overlay backed by the gaming-topology Artix image under `$HOME/.cache/rynit-vm`.

## Results

- `makepkg --noconfirm --force --clean` and the package check phase completed inside Artix. The full Rynit workspace suite passed: 64 core library tests, 29 manager integration tests, three sleep CLI unit tests, three sleep CLI integration tests, plus compatibility, binaries, and documentation targets.
- `rynit 0.1.0-44` and `rynit-tools 0.1.0-44` were built. The package files are included below.
- Smoke boot reached `smoke.target` and powered off cleanly: `manager_init_ms=11`, `target_ready_ms=302`, `shutdown_forced=false`, root remounted read-only, no managed mounts remaining, QEMU status 0.
- Dinit recovery reached its serial login successfully: QEMU status 0.
- CLI tests use a fake `loginctl` to verify suspend/hibernate dispatch, status propagation, quiet mode, and rejection of unsupported scope/options. These tests do not issue actual sleep requests.
- Headless QEMU did not test physical suspend/resume, disk hibernation, or device wake behavior.

## Reproduction

From the repository root, with the existing VM state directory:

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 vm/lab.py deploy --build-in-guest --linked \
  --base $HOME/.cache/rynit-vm/artix.gaming-topology.qcow2 \
  --output $HOME/.cache/rynit-vm/artix.sleep-cli-r44.qcow2
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 vm/lab.py --timeout 120 test smoke \
  --image $HOME/.cache/rynit-vm/artix.sleep-cli-r44.qcow2
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 vm/lab.py --timeout 120 test dinit \
  --image $HOME/.cache/rynit-vm/artix.sleep-cli-r44.qcow2
```

The build export and serial transcript include package checks and test results. The VM image remains in the cache path above to avoid consuming additional space on `$RYNIT_STORAGE`.

## Source checksums

`source-sha256.txt` records the source files used for the run. `SHA256SUMS` verifies all artifacts included in this report.
