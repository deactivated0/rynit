# Fallible mount-path preparation: Artix TCG validation

## Result

The source at `ab75886` was built and deployed into a linked overlay of the
retained Artix package-validation guest. The guest accepted 157 service units
and 133 ordering edges; `qemu-img check` reported no errors.

The dedicated `namespace` scenario booted Rynit as PID 1 under QEMU 11.1.3
multi-threaded TCG (4 vCPUs, 4096 MiB). The harness passed the guest checks
for read-only paths, private `/tmp` and `/var/tmp`, unsafe symlink and
writable-parent rejection, denied working directories, and mount propagation
in both directions. It also required all 30 plain-versus-isolated launch
pairs to complete. Rynit reached the target and login prompt and shut down
without force; the root was read-only, no managed mounts remained, and QEMU
exited 0.

This validates the prepared path behavior in the guest. TCG latency values
are functional diagnostics and are not service-start or boot-speed results.
The launch pairs are not used as performance evidence.

## Artifacts

All artifacts remain on Games2:

- Linked guest: `/mnt/Games2/rynit/vm/state/rynit-mount-path-fallible-tcg-20261230-r1.qcow2`
- Deployment trace: `/mnt/Games2/rynit/vm/state/rynit-mount-path-fallible-tcg-20261230-r1-deploy.serial`
- Namespace trace: `/mnt/Games2/rynit/vm/state/rynit-mount-path-fallible-tcg-20261230-r1-namespace-test.serial`

| Artifact | SHA-256 |
|---|---|
| Linked guest | `d66de001b5dbb917bb08b1195445a79de4070bd1824a164da4b2de11f6c38829` |
| Deployment trace | `ef29ba0e0c288c2fd8a8a9eb862d09f268b4bbd9e90bfec5c24217522e510a67` |
| Namespace trace | `588b0d41b83e7a390dd61e8a5f4059fd04564fd22dca5e064806afb8cab99975` |

## Reproduction

```sh
CC=/mnt/Games2/rynit/vm/state/zig-cc-clippy.sh \
CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=/mnt/Games2/rynit/vm/state/zig-cc-clippy.sh \
AR=/mnt/Games2/rynit/vm/tools/zig-ar.sh \
RANLIB=/mnt/Games2/rynit/vm/state/tools/zig-0.17.1/ranlib \
RYNIT_LAB_ACCEL=tcg \
python3 vm/lab.py --verbose deploy --linked \
  --base vm/state/artix-current-source-package-validation-20261230-r1.qcow2 \
  --output vm/state/rynit-mount-path-fallible-tcg-20261230-r1.qcow2

RYNIT_LAB_ACCEL=tcg python3 vm/lab.py --timeout 180 test namespace \
  --image vm/state/rynit-mount-path-fallible-tcg-20261230-r1.qcow2
```

## Limits

This is an Artix x86_64 functional check under software-emulated TCG, not a
KVM or physical performance benchmark. It does not test allocator failure
injection. No GPU, passthrough, or game test was run.
