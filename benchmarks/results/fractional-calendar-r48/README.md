# Fractional calendar timer verification (Artix KVM r48)

This report verifies timer parsing and firing behavior in a disposable Artix x86_64 KVM guest. It is not a competitive boot benchmark.

## Results

- The in-guest Artix build installed `rynit 0.1.0-36`; package tests passed: 55 library tests, 21 manager integration tests, and all other workspace package suites, with no failures.
- Fractional seconds accept one through nine digits. The Artix activation fixture scheduled `18:00:00.375`; the service recorded `18:00:00.380718851`, 5,718,851 ns after the requested boundary in this run.
- The test also rechecked periodic and persistent timers, wildcard path triggers, explicit calendar scheduling, and orderly shutdown.
- The Rynit activation guest exited 0. Shutdown was not forced, root was remounted read-only, and there were no remaining managed mounts.
- The same packaged image booted the preserved Dinit recovery entry to its console login and exited QEMU with status 0.
- The deployment log records clean qcow2 checks for the VM overlay and published image.

## Artifacts

- `*.serial` and `*.json` retain raw serial output and machine-readable run summaries.
- `packages/` retains the seven exported Artix package files from this build.
- The bootable linked QCOW2 remains at `vm/state/artix.fractional-calendar-r48.qcow2`, backed by `vm/state/artix.path-glob-r47.qcow2`; it is not duplicated here.
- Failed test setup attempts, if any, are not counted as passing evidence.
