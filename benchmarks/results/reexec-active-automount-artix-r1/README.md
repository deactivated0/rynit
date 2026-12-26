# Active automount re-exec on Artix KVM

The `0.1.0-61` test packages passed four repeated QEMU/KVM runs with an already-triggered autofs mount and its backing `Mount` unit active during PID 1 re-execution. Every run preserved PID 1 start time, both kernel mount identities, and mounted file contents; the idle deadline was restored, the backing mount expired, a later access remounted it, and shutdown completed without force with the root filesystem read-only and no managed mounts left. QEMU exited 0 in every run.

The fixture uses an 8-second `TimeoutIdleSec`. The final verification read after re-exec can leave the kernel's autofs expiry request temporarily ineligible. The serial traces show Rynit making an expiry attempt, receiving no request, retrying after the configured interval, then handling the expiry request and unmounting the backing unit. The test therefore waits 20 seconds before requiring expiry and reactivation; this is functional coverage, not a boot-time measurement.

The same package image also passed one settled `Mount` re-exec test, one idle-automount re-exec test, a full smoke boot with orderly shutdown, and Dinit recovery to the serial login prompt. The smoke test observed its serial login marker at 9,070 ms; this fixture timing is not a competitive boot measurement. The linked image layer is about 11.1 MiB and passes `qemu-img check`; it uses the previously saved Artix image as its backing file. The boot kernel and initramfs are in `vm/state/installed/artix.reexec-active-automount-r1.qcow2/`.

Host verification passed the feature-gated all-target Rust workspace suite, strict all-feature Clippy, all 67 VM harness tests, and guest shell syntax checks. The Artix in-guest package check passed 157 core tests and 36 manager integration tests. These results establish functionality for this handoff subset; they do not establish a boot-speed advantage or production readiness. No GPU gaming test or GPU passthrough was run.

## Evidence

- Saved linked QCOW2 image
- Test-only Artix package archives and in-guest build log
- `qemu-img check` and repeated run JSON/serial traces
- SHA-256 manifest for raw traces, image, boot files, and packages

The host Rust, Clippy, and VM harness logs plus the exact commands are retained in `raw/`. The `manager_init_ms`, `target_ready_ms`, and `success_ms` fields in each JSON report describe these functional fixture boots only. They are not comparative benchmark samples.
