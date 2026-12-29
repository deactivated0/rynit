# Current Artix TCG package and manager fixture validation

This report records functional checks from source commit `b694941`. The guest
used Artix Linux x86_64, 4 vCPUs, 4 GiB RAM, and QEMU TCG, with a linked
disposable overlay on `artix.compare-r75.qcow2`. These runs are not performance
benchmarks; their timings are excluded from the public comparison matrix.

## Large-graph test failure and fix

The first current-source package run failed in
`dependency_listing_includes_its_marker_within_the_byte_limit` before it ran
`daemon-reload` or examined the command output. The test installed a 1,025-unit
graph before starting its user manager, while the shared test helper allowed
eight seconds for that manager to become ready. Under TCG the setup exceeded
that unrelated readiness deadline and returned `user manager did not reach
readiness`.

The test now starts the normal small fixture, writes the 1,025-unit graph, and
loads it through `daemon-reload`. It still checks the 55 KiB output bound and
the final `… listing limited` marker. The focused host test passed 1/1, and the
Artix TCG package run passed the revised test. Formatting and strict
`rynit --tests` Clippy also passed after the fixture change.

The `ExecReload` integration test also passed in the current Artix run. The
exact cause of the older 500 ms package-check failure remains unconfirmed
because that run did not preserve the failing `rynctl` stderr.

## Results

- The `1.0.0-3` split core packages built and installed in the guest.
- All 361 Rust tests passed; the manager integration suite passed 57/57.
- Shell completion checks, `rynctl` compiler-profile output/exit-code checks,
  and validation of 148 units with 119 ordering edges passed.
- The focused host manager test passed 1/1; formatting and strict manager-test
  Clippy passed after the fixture change.
- QEMU exited 0 during deployment, and `qemu-img check` found no errors in the
  linked output image.
- A direct Rynit smoke boot reached the serial login prompt and powered off
  cleanly. Dinit recovery reached `DINIT_RECOVERY_READY` and the login prompt.
- A two-boot persistent-logging test passed its ENOSPC failure/recovery and
  root-filesystem recovery checks; both boots shut down cleanly.
- No GPU, passthrough, game, or FPS testing ran.

## Scope

These checks validate package and functional behavior only. They add zero KVM
performance samples. Kernel-to-PID-1, readiness, login, command response, and
shutdown comparison values remain **Not measured** in the current benchmark
matrix. Raw serial logs, package archives, and QCOW2 files remain on Games2 and
are not included in the source repository.
