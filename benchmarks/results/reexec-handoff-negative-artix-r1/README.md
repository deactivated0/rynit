# Re-exec malformed-handoff recovery on Artix

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

**Result: passed.** Separate disposable KVM boots injected a malformed descriptor manifest and an unsupported handoff-envelope version. In both cases the replacement rejected the handoff, the previous PID 1 image resumed from its valid rollback snapshot, the required service and target remained active, and shutdown was orderly. Dinit recovery also reached the serial login prompt on the same image.

## What the tests exercise

- The manifest case sets a reserved field in the sealed descriptor manifest. The replacement rejects it with `reserved manifest fields are nonzero`.
- The version case changes the complete handoff envelope version to `u16::MAX`. The replacement rejects it with `unsupported complete handoff version`.
- The fault fixture is a separate sealed memfd. The original valid snapshot remains in the rollback bundle. The replacement marks the test descriptor close-on-exec, so rollback resumes from the original snapshot and does not leak the corrupt fixture.
- Each recovery asserts unchanged PID 1 and service PID/start time, active service and required target, `NRestarts=0`, both completed start-hook markers, one post-rollback service log marker, and a successful manager IPC response. The host runner also requires the precise decoder error and exactly one matching fault marker.

## Artix VM results

The test package was built and installed inside Artix with `vm-reexec-test`. The guest PKGBUILD check passed, including `malformed_vm_handoff_memfds_are_sealed_and_rejected`; its serial build log records 185 library tests and 37 manager integration tests passing. Host checks also passed: feature-gated Rust tests, strict all-target Clippy, formatting, and 91 Python lab-harness tests.

| Boot | Manager init | Target ready | Shutdown / recovery |
|---|---:|---:|---|
| Malformed manifest | 910 ms | 1,151 ms | Unforced; root read-only; zero managed mounts; QEMU status 0 |
| Unsupported version | 836 ms | 1,111 ms | Unforced; root read-only; zero managed mounts; QEMU status 0 |
| Dinit recovery | — | Serial login at 13,368 ms | QEMU status 0 |

These timings are functional-run observations, not competitive boot benchmarks.

The VM used Artix x86_64, KVM, host CPU, 4 vCPUs, 4 GiB RAM, VirtIO storage/network, and serial-only output (`-display none`). No GPU device, passthrough, graphics test, or gaming test was used. The final linked QCOW2 passed `qemu-img check`; the image, caches, and reports are on Games2.

## Failed attempt retained

The first attempt corrupted the exact snapshot included in the rollback bundle. The replacement correctly refused the malformed manifest, but rollback then consumed the same corrupt snapshot and dropped to the emergency shell. That was a flaw in the test injection, not evidence of recovery. The final injection uses a second descriptor while retaining the original valid snapshot; both negative cases then recovered. The first trace is preserved and checksummed below.

## Artifacts

- Final linked Artix image: `artix-r66-handoff-negative-r2.qcow2`
- Guest package build and PKGBUILD checks: `artix-r66-handoff-negative-r2-deploy.serial`
- Malformed-manifest report and serial: JSON · serial
- Unsupported-version report and serial: JSON · serial
- Dinit recovery: report · serial
- First failed injection attempt: `artix-r66-handoff-negative-r1-reexec-handoff-manifest-test.serial`
- Host test logs: Rust tests · Clippy · Python harness
- Guest package archives: `artix-r66-handoff-negative-r2`
- Checksums for the package archives and text evidence (the linked QCOW2 image is excluded): `SHA256SUMS`. Run `sha256sum -c benchmarks/results/reexec-handoff-negative-artix-r1/SHA256SUMS` from the repository root.

## Scope still open

This closes the malformed-manifest and unsupported-version handoff gate only. Broader concurrent desktop-service combinations, repeated swapfile/ZRAM/device-mapper coverage, autofs expiry, and wider security and reliability testing remain on the [roadmap](../../../docs/roadmap.md). Replacement PID 1 termination, loader failure after `execve`, and panic-abort remain outside the validated recovery contract.
