# System IPC peer-credential check

**Result: passed in an isolated Artix KVM run.** The guest opened Rynit's protected system control socket to an unprivileged client by temporarily changing the socket mode inside the disposable VM. PID 1 rejected that peer based on its kernel-reported credentials; root control remained responsive and the normal socket-activation checks completed.

## Configuration

- Artix Linux x86_64, kernel/package baseline `7.3.8-artix1-1` and Rynit core packages `0.1.0-66`.
- QEMU/KVM Q35 with host CPU, 4 vCPUs, 4096 MiB RAM, VirtIO disk/network, serial console, and snapshot storage.
- VM image: `vm/state/artix-ipc-peer-auth-r1.qcow2`, with its digest in image-sha256.txt. VM images, caches, and traces are on `$RYNIT_STORAGE`.
- No GPU, passthrough, or game test ran.

## What the guest checked

The first unprivileged `rynctl show` was rejected with the system socket at mode `0600`. The test then changed only `/run/rynit/control` to mode `0666` inside the VM and issued the same request as UID 65534 (`nobody`). It failed; the guest restored mode `0600`, confirmed the service remained inactive, and ran a successful root `rynctl is-system-running` request. It then completed Unix, TCP, UDP, and `Accept=yes` socket activation, forced one service crash and recovered the listener, and powered off cleanly.

The run reached `socket-lab.target` with PID 1 initialized in 292 ms and the test target ready in 911 ms. QEMU exited 0, shutdown was not forced, the root filesystem was read-only, and no managed mounts remained. These are functional-test timings, not boot-performance measurements. A separate Dinit recovery boot reached the serial login prompt and QEMU exited 0 when the harness stopped there; this does not measure Dinit shutdown.

The guest fixture, harness snapshot, service definitions, raw serial traces, and JSON reports are included here. SHA256SUMS covers the report bundle.

## Reproduce

From the repository root:

```bash
python3 vm/lab.py --timeout 300 deploy --refresh-fixtures --linked \
  --base vm/state/artix-sddm-reexec-r2.qcow2 \
  --output vm/state/artix-ipc-peer-auth-r1.qcow2

python3 vm/lab.py --timeout 150 test socket \
  --image vm/state/artix-ipc-peer-auth-r1.qcow2

python3 vm/lab.py --timeout 120 test dinit \
  --image vm/state/artix-ipc-peer-auth-r1.qcow2
```

Validate the retained image and report hashes with:

```bash
cd benchmarks/results/ipc-peer-auth-artix-r1
sha256sum -c SHA256SUMS
sha256sum -c image-sha256.txt
```

This closes one focused IPC-authorization check. The broader reliability/security release review remains open.
