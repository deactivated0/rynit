# Settled Mount re-execution: Artix KVM

## Result

The `0.1.0-59` test package preserves a settled, active native `Mount` unit across same-process PID 1 re-execution. The manager records the kernel's unique mount ID, checks it against the configured mount target before `execve`, restores the manager record, then repeats the identity check before reporting success. The path walk opens each directory component with `O_PATH|O_DIRECTORY|O_NOFOLLOW` and rejects untrusted parents.

Four independent QEMU/KVM boots on the final linked image passed. Each verified that PID 1 retained its start time, the mount unit remained active with the same mount ID, and data written to tmpfs before re-exec was still present afterward. Each then stopped the mount, verified that its mount-table entry disappeared, and powered off without forced shutdown. All reports have QEMU status 0, a read-only root at shutdown, and zero managed mounts remaining.

The same final image also passed the idle automount re-exec scenario and booted through the preserved Dinit recovery entry to serial login. The image passes `qemu-img check` and is 10.9 MiB, linked to `vm/state/artix.reexec-automount-r1.qcow2`. Keep both files and the corresponding files in `vm/state/installed/artix.reexec-mount-r2.qcow2/` together when using the lab runner.

## Test configuration

- Artix Linux x86_64, kernel 7.3.8-artix1-1
- QEMU/KVM `q35`, host CPU, 4 vCPUs, 4 GiB RAM
- VirtIO root storage, serial console, isolated snapshot boots
- Test-only `vm-reexec-test` build feature
- Artix `makepkg` package check: 157 core tests and 36 manager integration tests passed
- Host workspace all-target tests with `rynit/vm-reexec-test`, strict workspace Clippy, formatting, shell syntax, Python compilation, and all 66 VM harness tests passed
- No GPU test or GPU passthrough was performed

The final four functional-run measurements varied: manager initialization was 436, 36, 458, and 119 ms; target readiness was 666, 50, 501, and 160 ms. These values are noisy test telemetry, not a boot benchmark or a comparison with another init. Earlier package-replay and full-build rehearsal images also produced inconsistent timings; the boots used the text graph loader, and this report does not attribute that variation to graph caching. No performance conclusion is drawn from these runs.

## Reproduce

From the repository root, install the saved packages over the linked base and run the tests:

```bash
CARGO_TARGET_DIR=/tmp/rynit-target PYTHONPATH=vm python vm/lab.py deploy \
  --install-packages packaging/artifacts/2026-12-15-reexec-mount-test-r2 \
  --linked --base vm/state/artix.reexec-automount-r1.qcow2 \
  --output vm/state/artix.reexec-mount-repro.qcow2
PYTHONPATH=vm python vm/lab.py test reexec-mount \
  --image vm/state/artix.reexec-mount-repro.qcow2
PYTHONPATH=vm python vm/lab.py test reexec-automount \
  --image vm/state/artix.reexec-mount-repro.qcow2
PYTHONPATH=vm python vm/lab.py test dinit \
  --image vm/state/artix.reexec-mount-repro.qcow2
```

The full in-guest build layer was kept in temporary storage. Saved package archives were replayed onto the persistent base to produce the compact linked image without modifying the base. Raw serial logs and JSON reports for all final runs are in `raw/`; SHA-256 hashes for the image, base, boot files, packages, and reports are in `SHA256SUMS`.

## Scope limits

This covers settled active `Mount` units only. In-flight mount workers, queued unmounts, swap units, crypt mappings, autofs expiry workers, handled autofs requests, and full desktop service-state re-execution remain unsupported. Unique identity verification uses `STATX_MNT_ID_UNIQUE`; on kernels without that interface Rynit refuses this re-exec state safely. This is a functional reliability result, not a competitive performance claim.
