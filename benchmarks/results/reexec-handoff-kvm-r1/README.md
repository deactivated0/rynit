# Aggregate handoff snapshot Artix KVM check r1

A current-source Rynit release binary built with debug assertions was deployed to a disposable linked Artix QCOW2 overlay. The event-loop audit now round-trips the aggregate `HandoffSnapshot` (descriptor manifest, lifecycle projection, and scheduler projection) through its bounded envelope during PID 1 operation.

## Results

- Guest: Artix x86_64 under KVM; disposable overlay backed by the prior lifecycle-audit image.
- Smoke target reached; manager initialization: 19 ms; target readiness: 33 ms.
- Shutdown was orderly: no forced termination, root read-only, zero managed mounts remaining, QEMU status 0.
- The same overlay booted the Dinit recovery entry and reached its marker in 2,149.6 ms; QEMU status 0.
- Deployment, smoke, Dinit serial logs, JSON summaries, boot timeline, binary/source hashes, and overlay hash are retained here. The base image and host boot setup were unchanged.

This validates aggregate encoding and event-loop audit in a running Artix PID 1. It does **not** implement descriptor transfer or restore the manager across `execve`; `rynctl daemon-reexec` remains unavailable.
