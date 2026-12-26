# Source-token ownership Artix KVM check r4

A current-source Rynit release binary with debug assertions was deployed to a disposable linked Artix QCOW2 overlay. The descriptor manifest now rejects assigning a source token to multiple unrelated runtime objects and requires an automount control descriptor to share its token with exactly one activation-watch descriptor.

## Results

- Guest: Artix x86_64 under KVM; overlay built from the prior log-reader audit image.
- Smoke target reached readiness; manager initialization 16 ms and target readiness 43 ms.
- Shutdown was orderly: no forced kill, root read-only, zero managed mounts remaining, QEMU status 0.
- The same overlay booted Dinit recovery in 2,207.1 ms, QEMU status 0.
- Deployment/smoke/recovery serial logs, JSON summaries, boot timeline, source/binary hashes, and the disposable overlay hash are retained here. The QCOW2 layer depends on temporary backing images in `/tmp/rynit-lab-state`.

The previous r3 Artix run exercised live log-reader state under the dedicated logging and ENOSPC recovery test. This r4 run validates the additional source-token ownership checks in the current PID 1 build. Descriptor transfer and manager restoration remain unimplemented.
