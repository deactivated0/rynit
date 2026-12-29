# Artix KVM automount re-exec refusal

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

The feature-gated Rynit package passed an Artix x86_64 QEMU/KVM test covering outstanding autofs requests and mount workers. Re-exec was refused during both an attach request and an expiry request while the detach worker was held. PID 1 and the fixture service retained their identities, manager IPC stayed responsive, and each worker completed after release. A settled automount state then re-executed successfully; expiry completed and a later access reactivated the mount. The guest shut down without force, with root read-only and no managed mounts remaining; QEMU exited 0.

The same image booted the explicit Dinit recovery menu entry. It reached `DINIT_RECOVERY_READY` and the serial login prompt; QEMU exited 0. This verifies the recovery path remains available after the Rynit test deployment.

These are reliability checks, not boot-performance comparisons. The reported readiness and elapsed times below are fixture-run timings and must not be used as competitive boot results.

## Build and validation

- Built in the Artix guest from source with `vm-reexec-test`, producing `rynit`, `rynit-tools`, `rynit-services`, and the Artix integration package.
- The guest package check passed all 246 Rust tests and shell-completion checks. Transient Cargo test files were placed in the guest `/run` tmpfs; the package build cache and VM image remained on the Games2-backed guest disk.
- The host feature-gated crate suite passed serially: 246 passed, 0 failed. The VM Python harness passed 96 tests. A separate four-thread run had two manager-test failures; both passed in serial isolation, and the package test configuration remains serial. The failed run and isolated reruns are retained in `raw/`.
- QEMU used KVM, host CPU passthrough, 4 vCPUs, 4 GiB RAM, VirtIO storage and networking. No GPU test or GPU passthrough was used.
- The linked test image is artix-r66-automount-refusal-r2.qcow2, backed by the unchanged `artix-r66-desktop.qcow2`. The image passed `qemu-img check`. Updated kernel/initramfs and package archives are retained under `vm/state/` and covered by `SHA256SUMS`.
- During image preparation, the deploy helper recorded `RYNIT_DEPLOY_ROOT_SYNCED_RW` after a root read-only remount returned busy; it synced and powered off with QEMU status 0. The subsequent refusal test shut down with root read-only, and the Dinit recovery boot passed. This preparation detail is preserved in the raw deployment trace.

Measured functional markers:

| Check | Result |
| --- | --- |
| PID 1 initialization | 356 ms |
| Test target ready | 399 ms |
| Attach request refusal, worker completion, settled re-exec | Passed |
| Expiry request refusal, worker completion, reactivation | Passed |
| Test guest shutdown | 23,763 ms; not a boot benchmark |
| Dinit recovery marker | 15,271 ms; QEMU status 0 |
| Dinit serial login prompt | 16,322 ms; QEMU status 0 |

## Reproduction

From the repository root, rebuild the linked test image and packages:

```sh
env TMPDIR=$RYNIT_WORKSPACE/vm/state/tmp PYTHONPATH=vm \
  python3 vm/lab.py --timeout 3600 deploy --build-in-guest --vm-reexec-test \
  --desktop-guest --linked \
  --base vm/state/artix-r66-desktop.qcow2 \
  --output vm/state/artix-r66-automount-refusal-r2.qcow2
```

Run the refusal and Dinit recovery checks:

```sh
env TMPDIR=$RYNIT_WORKSPACE/vm/state/tmp PYTHONPATH=vm \
  python3 vm/lab.py --timeout 240 test reexec-automount-refusal \
  --image vm/state/artix-r66-automount-refusal-r2.qcow2

env TMPDIR=$RYNIT_WORKSPACE/vm/state/tmp PYTHONPATH=vm \
  python3 vm/lab.py --timeout 240 test dinit \
  --image vm/state/artix-r66-automount-refusal-r2.qcow2
```

## Evidence

`raw/` contains the deployment, package test, export, refusal test, Dinit recovery, and host test logs and serial transcripts. `SHA256SUMS` covers those files plus the linked image, its kernel/initramfs, and the built package archives. No host init or boot configuration was changed, and no native deployment was performed.
