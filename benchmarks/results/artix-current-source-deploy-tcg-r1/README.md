# Current-source Artix deploy and smoke check

## Result

On 2026-12-30, the checkout at `6b74e03` was built with the Games2-local
Zig compiler wrapper and deployed as a linked overlay on the retained Artix
package-validation guest. The guest accepted 157 service units and 133
ordering edges. `qemu-img check` reported no image errors.

The deployed image then booted under QEMU 11.1.3 multi-threaded TCG with 4
vCPUs and 4096 MiB RAM. Rynit reached `smoke.target`, printed its completion
marker and the login prompt, then shut down without a forced poweroff. The
shutdown marker reported a read-only root and zero managed mounts remaining;
QEMU exited with status 0.

| Functional marker | Observed time |
|---|---:|
| Rynit manager initialized | 610 ms |
| `smoke.target` ready | 1,931 ms |
| Console login prompt | 12,374 ms |
| Kernel poweroff marker | 35,074 ms |

These are single-run TCG diagnostics. Software emulation is not a boot-speed
benchmark and these values must not be compared with KVM results or physical
hardware.

## Scope limits

This verifies deployment and the console smoke path for checkout `6b74e03`.
It does not establish competitive performance or validate other distributions
or architectures. KVM remains unavailable to this account because it cannot
access `/dev/kvm`. No GPU, passthrough, or gaming test was run.

## Artifacts

All VM artifacts remain on Games2:

- Linked image: `/mnt/Games2/rynit/vm/state/rynit-current-source-deploy-tcg-20261230-r1.qcow2`
- Deployment trace: `/mnt/Games2/rynit/vm/state/rynit-current-source-deploy-tcg-20261230-r1-deploy.serial`
- Smoke trace: `/mnt/Games2/rynit/vm/state/rynit-current-source-deploy-tcg-20261230-r1-smoke-test.serial`

| Artifact | SHA-256 |
|---|---|
| Linked image | `d836da0e4aa6d8bcf7bdf764dbdf3926469f08aa0e2ba03d0ad403718b875bc5` |
| Deployment trace | `c74937adcce8d08a0482e4388f96ebdacdfb8ed84dc77828f23090767e932be4` |
| Smoke trace | `65d3dc91ed7d75ac5886866d428017b3762aaefa2fcae3f94daae2a5aa9180d7` |

## Reproduction

```sh
CC=/mnt/Games2/rynit/vm/state/zig-cc-clippy.sh \
CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=/mnt/Games2/rynit/vm/state/zig-cc-clippy.sh \
AR=/mnt/Games2/rynit/vm/state/vendor/usr/bin/ar \
RANLIB=/mnt/Games2/rynit/vm/state/vendor/usr/bin/ranlib \
RYNIT_LAB_ACCEL=tcg \
python3 vm/lab.py --verbose deploy --linked \
  --base vm/state/artix-current-source-package-validation-20261230-r1.qcow2 \
  --output vm/state/rynit-current-source-deploy-tcg-20261230-r1.qcow2

RYNIT_LAB_ACCEL=tcg python3 vm/lab.py test smoke \
  --image vm/state/rynit-current-source-deploy-tcg-20261230-r1.qcow2
```
