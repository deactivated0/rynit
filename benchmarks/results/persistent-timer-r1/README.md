# Persistent calendar timer validation (Rynit 0.1.0-31 source)

This is functional validation, not a boot-time or timer-latency benchmark. The guest was an isolated Artix x86-64 KVM image with a VirtIO root disk; all guest filesystem and package operations ran inside QEMU. The image was derived from the current Dinit recovery image, and both boot paths were exercised.

## Results

- `cargo test --workspace`: passed, including 47 library tests, 18 manager integration tests, and the package binary tests (74 total; zero failures).
- `python3 -m py_compile benchmarks/repair_image.py`: passed.
- `python3 -m unittest discover -s benchmarks -p 'test_compare.py'`: 5 passed.
- Artix `activation-lab.target`: passed. The fixture starts an hourly persistent timer with an old timestamp, confirms one catch-up and timestamp advancement, then restarts the timer and confirms no duplicate catch-up. Rynit reported `manager_init_ms=204`, `target_ready_ms=668`, graceful shutdown, and QEMU exit 0. Those values describe this test boot; they are not comparative performance measurements.
- Dinit recovery: passed on the same deployed disk; console login marker observed and QEMU exited 0.

## Artifacts

The adjacent JSON files retain the supervisor's machine-readable summaries. The serial traces retain guest output, including timer assertions and the recovery boot. `artix.timer-persistent-r1-deploy.serial` also retains an earlier failed fixture-only attempt against a base image with stale binaries; the successful deployment used freshly built binaries. The failed attempt did not modify the base image or host configuration.

The test image and linked deployment overlays live under `vm/state/` on `$RYNIT_STORAGE` and are intentionally not copied into this report directory.
