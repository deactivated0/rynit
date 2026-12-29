# Stream and datagram socket re-exec on Artix

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

The feature-gated Rynit image passed four independent `reexec-socket` QEMU boots. A first client held one accepted Unix stream connection open while a second connection queued behind it. PID 1 re-executed with the queued descriptor, kept the same PID identity, and delivered the queued client's response after the first client closed. Each boot also verified a live `Accept=no` Unix datagram socket and service before and after re-exec, ordinary stream socket activation, and a clean poweroff.

The same updated image booted through its Dinit recovery entry to `DINIT_RECOVERY_READY` and the serial login prompt.

| Check | Result |
| --- | --- |
| KVM deploy | QEMU status 0; guest deployment completed in 87.96 s |
| Socket re-exec | Four of four boots preserved PID 1 identity, the queued stream, and the datagram response |
| Shutdown | All four were not forced; root read-only; no managed mounts left; QEMU status 0 |
| Dinit recovery | Ready marker and serial login reached; QEMU status 0 |
| Readiness test | Rynit target reported 21–239 ms across these functional runs; not a boot benchmark |

## Reproduction

The disposable linked image used the existing Artix r61 base and the VM-only re-exec test package:

```sh
RYNIT_LAB_STATE=/tmp/rynit-compare-r61 \
RYNIT_LAB_SCRATCH=/dev/shm \
CARGO_TARGET_DIR=/tmp/rynit-cargo-target \
PYTHONPATH=vm python vm/lab.py --timeout 120 deploy \
  --base /tmp/rynit-compare-r61/artix.r61.base.qcow2 \
  --output /tmp/rynit-compare-r61/artix.r61.reexec-socket-queue.qcow2 \
  --linked --build-in-guest --vm-reexec-test

RYNIT_LAB_STATE=/tmp/rynit-compare-r61 \
RYNIT_LAB_SCRATCH=/dev/shm \
PYTHONPATH=vm python vm/lab.py --timeout 120 test reexec-socket \
  --image /tmp/rynit-compare-r61/artix.r61.reexec-socket-queue.qcow2

RYNIT_LAB_STATE=/tmp/rynit-compare-r61 \
RYNIT_LAB_SCRATCH=/dev/shm \
PYTHONPATH=vm python vm/lab.py --timeout 120 test dinit \
  --image /tmp/rynit-compare-r61/artix.r61.reexec-socket-queue.qcow2
```

## Scope

This verifies Unix stream listeners, queued connected Unix stream descriptors in FIFO order, and an `Accept=no` Unix datagram listener and active service across PID 1 re-exec. It does not verify active swap/crypt handoff, broad desktop service combinations, or recovery if the replacement executable starts but then fails while restoring. The readiness measurements are not compared against Dinit and must not be read as speed claims. No GPU, game, or passthrough test was run.

Raw deploy, four re-exec runs, and Dinit recovery serial logs plus harness JSON are stored beside this report. `SHA256SUMS` covers the raw evidence files.
