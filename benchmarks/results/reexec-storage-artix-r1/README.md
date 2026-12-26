# Active storage re-execution on Artix (2026-12-15)

## Result

One Artix x86_64 KVM test boot re-executed PID 1 while an encrypted data filesystem, its LUKS device-mapper mapping, an independent LUKS swap mapping, and active swap remained live. The guest emitted:

```
RYNIT_REEXEC_STORAGE_SUCCESS pid1_same=1 crypt_mappings_same=1 swap_active=1 mounted_data_same=1
```

The test compared PID 1's `/proc` start time and mapper device numbers across `rynctl daemon-reexec`, checked both crypt units and the mount stayed active, checked swap remained active in `/proc/swaps`, and checked encrypted data after re-exec. The LUKS scenario then completed its existing ownership, partial-open cleanup, hotplug-recovery, and shutdown checks. Its deliberate malformed-configuration negative cases also appear in the serial log; the run report has `error: null` and QEMU exited 0.

This is one functional storage handoff run, not a repeated reliability campaign or a boot benchmark. The image also booted its Dinit recovery entry to `DINIT_RECOVERY_READY` and the serial login prompt. Rynit shutdown was non-forced, remounted root read-only, left zero managed mounts, and powered off with QEMU status 0.

## Build and run

The VM harness built the Artix packages in the guest, included the optional Artix integration package required for udev mapper aliases, and deployed to a linked disposable QCOW2 image. The relevant commands were:

```sh
RYNIT_LAB_STATE=/dev/shm/rynit-storage-reexec RYNIT_LAB_SCRATCH=/dev/shm \
  python3 vm/lab.py deploy --build-in-guest --with-extras artix --linked \
  --base /dev/shm/rynit-storage-reexec/artix.storage-reexec.qcow2 \
  --output /dev/shm/rynit-storage-reexec/artix.storage-reexec-artix.qcow2

RYNIT_LAB_STATE=/dev/shm/rynit-storage-reexec RYNIT_LAB_SCRATCH=/dev/shm \
  python3 vm/lab.py --timeout 180 test luks \
  --image /dev/shm/rynit-storage-reexec/artix.storage-reexec-artix.qcow2

RYNIT_LAB_STATE=/dev/shm/rynit-storage-reexec RYNIT_LAB_SCRATCH=/dev/shm \
  python3 vm/lab.py --timeout 120 test dinit \
  --image /dev/shm/rynit-storage-reexec/artix.storage-reexec-artix.qcow2
```

The Rynit test report recorded 7 ms manager initialization, 8,105 ms target readiness, orderly shutdown, and QEMU status 0. These timings include the LUKS test workload and are not comparable boot measurements. The Dinit recovery report recorded QEMU status 0 and a login prompt.

## Reproducibility and limits

Raw serial logs and JSON harness reports are in `raw/`. `SHA256SUMS` covers those files and the test package archives. The four Artix package archives are preserved in `packaging/artifacts/2026-12-15-reexec-storage-artix-r1/`.

The disposable QCOW2 image was 495 MiB and stayed in `/dev/shm` because Games2 had 461 MiB free; it was intentionally not copied onto the nearly full filesystem. Its SHA-256 during the run was `d718b040b1dac18211a70a27d0c314690481d8485eee395508566f2110355a5e`. Rebuild the image with the command above to repeat the test. This run does not validate repeated recovery after crashes, alternate swapfile/ZRAM layouts, other device-mapper stacks, or full desktop service re-execution. No GPU, game, or passthrough test was run.
