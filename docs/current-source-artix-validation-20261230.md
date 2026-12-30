# Current-source Artix package validation

On 2026-12-30, the current Rynit source was built and checked inside a disposable Artix Linux x86_64 KVM guest. The package version was `1.0.0-3`; the Rust and package source matched commit `3f26135`. VM images, package archives, caches, and serial logs stayed under Games2 and are not included in the source repository.

## Package check

The guest completed the Artix `makepkg` check and reached `RYNIT_DEPLOY_COMPLETE`. The test output contained 385 passing Rust tests and no failures, including 290 core tests and 61 manager integration tests. Shell completion checks, `rynctl` output and exit-code checks, and unit-graph verification (150 units, 125 ordering edges) also passed. QEMU exited successfully and `qemu-img check` reported no image errors.

## Mount re-execution check

A test-enabled build of the same source was booted as PID 1 with `reexec-mount.target`. The `reexec-mount` scenario passed: PID 1 identity, the active mount identity, and tmpfs data survived re-execution; the mount stopped cleanly; shutdown left the root read-only with zero managed mounts; and QEMU exited with status 0. The one-run functional timestamps were 378 ms to manager initialization, 465 ms to target readiness, and 5,151 ms to the scenario success marker. They are test diagnostics, not performance samples.

The first attempt used a production fixture image without `reexec-mount.target`, so the harness timed out before the scenario ran. The test-only fixture was then staged in a separate linked overlay and the test passed. No Rynit test assertion failed.

This follow-up did not test Dinit recovery, desktop readiness, or gaming performance. No GPU or passthrough test ran. The temporary `/dev/kvm` ACL used for the guest was restored byte-for-byte to its original access rules after each run.
