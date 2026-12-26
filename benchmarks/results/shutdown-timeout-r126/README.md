# PID 1 forced shutdown timeout, r126

The current-source Artix KVM run verifies the system PID 1 forced-shutdown path. The test target starts a notification service whose fixture ignores SIGTERM and remains blocked; its 90-second unit stop timeout exceeds Rynit's 40-second global shutdown deadline. A second oneshot requests SIGTERM for PID 1. If the fixture exits on SIGTERM or the manager times out early, the test fails.

At the 40-second deadline after `RYNIT_SHUTDOWN_BEGIN`, Rynit emitted `RYNIT_SHUTDOWN_TIMEOUT_FORCED_KILL`, killed tracked services, synced and remounted the root filesystem read-only, reported zero managed mounts remaining, and QEMU observed kernel poweroff. The machine-readable report records `shutdown_forced=true`, `shutdown_root_read_only=true`, `managed_mounts_remaining=0`, and `qemu_status=0`. The marker appeared 40.00 seconds after shutdown began; guest setup and final kernel poweroff account for the remaining VM time.

The test used QEMU 11.1.3 with KVM and host CPU passthrough, 4 vCPUs, 4 GiB RAM, VirtIO storage/network, and Artix kernel `7.3.8-artix1-1`. It ran from an isolated linked QCOW2 image and did not alter the host. Image-chain hashes and raw serial/JSON evidence are retained in this directory. The image itself was temporary under `/tmp/rynit-lab-r126` because the Games2 filesystem had insufficient free space for another multi-gigabyte image.

Reproduce on a disposable packaged image with:

```sh
python3 vm/lab.py deploy --linked \
  --base /path/to/artix.packaged.qcow2 \
  --output /path/to/artix.shutdown-timeout.qcow2
python3 vm/lab.py --timeout 75 test shutdown-timeout \
  --image /path/to/artix.shutdown-timeout.qcow2
```

The deploy uses the current host-built Rynit binaries and stages the test fixture and units into the guest. The test must remain in QEMU because it requests shutdown from PID 1.
