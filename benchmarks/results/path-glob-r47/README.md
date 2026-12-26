# Artix path-glob activation and Dinit recovery (r47)

This is functional VM verification, not a boot-performance comparison. The guest is the Artix x86_64 KVM image `artix.path-glob-r47.qcow2`; it uses QEMU virtual hardware, so these timings are not physical-machine boot claims.

## Results

- The packaged Rynit guest booted and shut down cleanly (`qemu_status=0`).
- Activation target: `activation-lab.target`; manager initialization 662 ms, target ready 1,592 ms.
- The Artix activation suite passed three recurring timer invocations, persistent missed-occurrence restoration, multiple path triggers, nested watch reattachment, `PathExistsGlob=` and symlink rejection, and wall-clock jump handling.
- Shutdown was orderly: `forced=false`, root remounted read-only, and no managed mounts remained.
- GRUB retained the separate Dinit recovery entry. It was selected explicitly; Dinit reached the serial login prompt and QEMU exited cleanly (`qemu_status=0`).
- The deployed package version was Rynit `0.1.0-35`. Its Artix Cargo test run reported 53 library tests and 21 manager integration tests passing, with zero failures.

## Evidence

- `deploy.*`: deployment and guest shutdown evidence.
- `activation.*`: test markers and structured activation/shutdown summary.
- `dinit-recovery.*`: serial boot to Dinit recovery login and structured QEMU summary.
- The full disposable VM image remains at `vm/state/artix.path-glob-r47.qcow2`; it is intentionally not duplicated in this report directory.

Earlier failed attempts are kept in the VM state logs and are not counted as passes: r45 exposed a fixture directory that correctly matched the wildcard; r46 completed guest work but failed host-side artifact publication across filesystems. The fixture and publication logic were corrected before r47.
