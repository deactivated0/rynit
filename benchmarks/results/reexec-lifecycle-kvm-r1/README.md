# Lifecycle audit Artix KVM check r1

This check boots a disposable Artix guest with the current Rynit release binary built with `CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true`. That compiles the descriptor and lifecycle snapshot audits into the manager. The binary and service fixtures were deployed inside the guest from a linked QCOW2 overlay; the Artix base and host boot configuration were not changed.

## Results

- Guest: Artix x86_64, KVM, host CPU passthrough, 4 vCPUs, 4096 MiB RAM.
- Rynit reached `smoke.target`; manager initialization was 9 ms and target readiness 18 ms in the retained smoke run.
- Smoke shutdown was orderly: `shutdown_forced=false`, root remounted read-only, zero managed mounts remained, and QEMU powered off successfully.
- The same image booted its Dinit recovery entry and reached the recovery marker in 2,160 ms.
- The package-build variant was attempted first but stopped after the guest's `pacman -Syu` remained at the kernel package install step for over 15 minutes. That run used a disposable overlay and did not change the base image. The successful validation used binary-only deployment to avoid repeating the unrelated kernel package update.

The raw deploy, smoke, and Dinit serial traces and JSON summaries are stored alongside this report. The Artix image remained in `/tmp/rynit-lab-state/artix-reexec-lifecycle-r2.qcow2` and is disposable; its SHA-256 is recorded in `sha256.txt`. Recreate it with:

```sh
CARGO_TARGET_DIR=/tmp/rynit-target \
CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true \
RYNIT_LAB_STATE=/tmp/rynit-lab-state \
python3 vm/lab.py --timeout 300 deploy --linked \
  --base /tmp/rynit-lab-state/artix.base.qcow2 \
  --output /tmp/rynit-lab-state/artix-reexec-lifecycle-r2.qcow2

RYNIT_LAB_STATE=/tmp/rynit-lab-state \
python3 vm/lab.py --timeout 180 test smoke \
  --image /tmp/rynit-lab-state/artix-reexec-lifecycle-r2.qcow2

RYNIT_LAB_STATE=/tmp/rynit-lab-state \
python3 vm/lab.py --timeout 120 test dinit \
  --image /tmp/rynit-lab-state/artix-reexec-lifecycle-r2.qcow2
```

## Limits

This verifies that the new partial lifecycle projection can be captured and round-tripped during real PID 1 event-loop activity. It does not implement or test `daemon-reexec`, transfer live descriptors, or restore a complete manager. It is a smoke and recovery check, not a competitive boot benchmark.
