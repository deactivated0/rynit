# Aggregate handoff with IPC state Artix KVM check r2

A current-source Rynit release binary built with debug assertions was deployed to a disposable linked Artix QCOW2 overlay. PID 1 event-loop audits now cross-check the bounded v2 aggregate envelope, including pending control-client goals/deadlines and log-waiter cursors against their manifest descriptors and manager source indexes.

## Results

- Guest: Artix x86_64, KVM, disposable linked QCOW2 overlay.
- Smoke target reached; manager initialization: 17 ms; target readiness: 32 ms.
- Shutdown was orderly: no forced termination, root read-only, zero managed mounts remaining, QEMU status 0.
- The same overlay booted the Dinit recovery entry and reached its marker in 2,170.1 ms; QEMU status 0.
- Deployment, smoke and recovery serial logs, JSON summaries, boot timeline, source/binary hashes, and the hash of the disposable overlay at `/tmp/rynit-lab-state/artix-reexec-handoff-r2.qcow2` are retained here. The overlay depends on its linked base images in that temporary lab directory and is not a portable standalone VM image. The base image and host boot setup were unchanged.

This exercises the request-state codec and cross-checks while PID 1 is running. Partial IPC reads, activation-watch internals, mount-worker and process/log buffers, descriptor transfer, and restore after `execve` remain unimplemented; `rynctl daemon-reexec` is unavailable.
