# Current-source Artix TCG PID 1 smoke

## Result

- Source: Rynit checkout `4e30731`.
- Base: the retained Artix image
  `artix-current-source-package-validation-20261230-r1.qcow2`; current
  release binaries and service definitions were staged into a new linked
  overlay.
- QEMU 11.1.3, multi-threaded TCG, 4 vCPUs, 4096 MiB RAM.
- The guest booted the current Rynit binary as PID 1, reached
  `smoke.target`, emitted `RYNIT_SMOKE_COMPLETE`, and reached the serial
  `login:` prompt.
- Shutdown was not forced. The shutdown marker reported the root read-only
  and zero managed mounts remaining. QEMU exited 0.
- Deployment graph verification accepted 157 units and 133 ordering edges.
- `qemu-img check` reported no image errors.

The recorded functional timestamps were 565 ms to PID 1 initialization, 1,670
ms to target readiness, 12,421 ms to the login prompt, and 35,981 ms to the
kernel poweroff marker. These are single-run TCG diagnostics. They are not
competitive boot measurements and must not be compared with KVM, physical
hardware, or another init system.

## Scope limits

This verifies a current-source PID 1 boot and the console smoke path. It does
not verify Dinit recovery, desktop readiness, package-manager installation
from scratch, or competitive performance. No GPU, passthrough, or game test
was run. KVM remains inaccessible to this account.

## Artifacts

VM images, serial traces, package archives, and build state remain on Games2.
The linked test image is
`/mnt/Games2/rynit/vm/state/rynit-current-source-tcg-smoke-20261230-r1.qcow2`.

| Artifact | SHA-256 |
|---|---|
| Linked QCOW2 image | `c13303e73f5f5c0af59b252ef34c876ce224eeb0246f53c9448724273704e88e` |
| Deployment serial trace | `404388a7f04ad22973209bd557391c41be297a6f0b6ae9d98608b78b8ce17ad4` |
| Smoke serial trace | `d7d869e51c2808fa20c54f8a64296092aa8bdf7fc445205a463c502644842cf4` |

## Reproduction

```sh
RYNIT_LAB_ACCEL=tcg TMPDIR=/mnt/Games2/rynit/vm/state/tmp \
RUSTUP_TOOLCHAIN=nightly \
CC=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/cc-host-glibc \
CXX=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/cxx-host-glibc \
AR=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/ar \
RANLIB=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/ranlib \
CARGO_HOME=/mnt/Games2/rynit/vm/state/cargo-home \
CARGO_TARGET_DIR=/mnt/Games2/rynit/vm/state/cargo-target-check \
RUSTFLAGS='-C linker=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/cc-host-glibc' \
python3 vm/lab.py deploy --linked \
  --base /mnt/Games2/rynit/vm/state/artix-current-source-package-validation-20261230-r1.qcow2 \
  --output /mnt/Games2/rynit/vm/state/rynit-current-source-tcg-smoke-20261230-r1.qcow2

RYNIT_LAB_ACCEL=tcg TMPDIR=/mnt/Games2/rynit/vm/state/tmp \
python3 vm/lab.py --timeout 180 test smoke \
  --image /mnt/Games2/rynit/vm/state/rynit-current-source-tcg-smoke-20261230-r1.qcow2
```
