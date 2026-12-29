# Artix shutdown timeout and forced cleanup

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

The latest Artix test image passed the global shutdown-deadline scenario in a disposable QEMU/KVM snapshot. A deliberately held service had `TimeoutStopSec=90s`; PID 1 reached its 40-second global shutdown deadline, killed the tracked process, synchronized and remounted the root read-only, and powered off. The forced cleanup is the expected outcome of this fixture. QEMU exited 0, and the harness reported zero managed mounts remaining.

| Measurement | Result |
| --- | ---: |
| Shutdown began after VM start | 3,812 ms |
| Forced-cleanup marker | 43,812 ms |
| Filesystem sync complete | 43,861 ms |
| Kernel poweroff | 43,869 ms |
| Root read-only / managed mounts | yes / 0 |
| QEMU exit | 0 |

The separate Dinit recovery trace on the identical base image reached its serial login prompt with QEMU exit 0. The test uses a disposable snapshot; it does not alter the base image. No GPU, passthrough, or gaming test ran.

## Configuration

- Artix Linux x86_64, kernel `7.3.8-artix1-1`; exact packages are in package-versions.txt.
- QEMU/KVM Q35, host CPU, 4 vCPUs, 4096 MiB RAM, VirtIO storage/network, serial console. The tested base image and backing chain are in image-sha256.txt and image-chain.txt; all files are on `$RYNIT_STORAGE`.
- The timeout fixture and source snapshots are included. SHA256SUMS covers this report.

## Reproduce

From the repository root:

```sh
python3 vm/lab.py --timeout 70 test shutdown-timeout \
  --image vm/state/artix-supervision-pressure-r1.qcow2
python3 vm/lab.py --timeout 120 test dinit \
  --image vm/state/artix-supervision-pressure-r1.qcow2
cd benchmarks/results/shutdown-timeout-artix-r1
sha256sum -c SHA256SUMS
sha256sum -c image-sha256.txt
```
