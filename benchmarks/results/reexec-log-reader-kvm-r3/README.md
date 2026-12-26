# Log-reader handoff audit Artix KVM check r3

A current-source Rynit release binary with debug assertions was deployed to a disposable linked Artix overlay. The debug PID 1 audit now snapshots the manager's service log-reader partial lines and rate-limit state, and cross-checks each reader token and unit against the active descriptor inventory.

## Results

- Guest: Artix x86_64 under KVM; base image and host boot configuration unchanged.
- The smoke target reached readiness; orderly shutdown remounted root read-only with zero managed mounts left, and QEMU returned 0.
- The dedicated `logging` test booted twice through `logging.target`. The first boot exercised archive persistence and full-root ENOSPC recovery (`RYNIT_LOG_READONLY_RECOVERY_VERIFIED`); both boots shut down orderly, root read-only, with zero managed mounts and QEMU status 0.
- The same disposable image passed Dinit recovery in 2,224.4 ms with QEMU status 0.
- Deploy, smoke, logging fixture/first/second boots, recovery serial logs and JSON, boot timeline, plus source/binary and disposable-image hashes are retained here. The QCOW2 layer depends on backing images in `/tmp/rynit-lab-state` and is not a standalone portable image.

This validates live debug capture of partial log-reader state alongside the other current snapshot sections. It does not preserve the persistent/in-memory log ring, reader file descriptors across `execve`, or restore the manager; daemon-reexec remains disabled.
