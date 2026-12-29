# Current-source Rynit and Dinit comparison (30 matched pairs)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Setup

Rynit `0.1.0-53` and Dinit `0.23.0-1` ran one Artix Linux guest image, kernel, initramfs, service graph, four KVM vCPUs and 4 GiB RAM. The workload activates mounts, hostname, loopback, a serial getty, and three supervised Unix-socket workers. The readiness marker waits for the getty and all workers. Boot order alternated within each pair. Each run used disposable QEMU writes. All 30 pairs completed without failed attempts.

The host was an AMD Ryzen 5 3600 running CachyOS kernel `7.3.4-1-cachyos`, with QEMU 11.1.3/KVM. The Artix guest kernel was `7.3.8-artix1-1`. Host cache eviction and unrelated host activity were uncontrolled. The QCOW2 backing chain and direct-boot kernel/initramfs hashes are in `configuration.json`. The chain was kept in temporary VM state and is not part of this repository; the deployment transcript records package versions and fixture validation.

## Results

| Metric | Rynit median | Dinit median | Paired median (Rynit − Dinit) | 95% median-rank interval |
| --- | ---: | ---: | ---: | ---: |
| Manager entry to workload readiness | 22.742 ms | 26.273 ms | −7.380 ms | −19.470 to +17.733 ms |
| QEMU launch to login prompt | 2,283.011 ms | 2,309.945 ms | −22.689 ms | −51.725 to +7.277 ms |
| PID 1 RSS | 3,092 KiB | 4,232 KiB | −1,142 KiB | −1,204 to −1,136 KiB |
| PID 1 PSS | 1,596 KiB | 2,898 KiB | −1,304 KiB | −1,366 to −1,298 KiB |

The intervals for workload readiness and login both include zero, so this run establishes no boot or login readiness winner. Rynit had lower PID 1 PSS in all 30 pairs. It recorded 45 more PID 1 read calls at readiness in the median pair. A separate, intrusive one-pair syscall trace saw more `read` and `openat` calls during Rynit's startup; it did not capture the opened path names or establish a cause ([trace notes](profile/README.md)). Readiness times were noisy on the shared host: the manager-to-ready sample standard deviations were 110.5 ms for Rynit and 91.7 ms for Dinit, with outliers above 300 ms. Treat the paired medians and intervals as this run's limited VM evidence, not as universal boot performance.

This is a small console workload, not a graphical desktop or gaming benchmark. It did not measure shutdown, settled idle wakeups, frame times or RX 590 performance. Physical GPU performance still requires native access or suitable GPU passthrough.

## Reproduction and raw evidence

The original 12 GiB guest image was a temporary linked QCOW2 overlay based on the Artix validation image. Rebuild an equivalent current Artix package image and stage the fixture, then run:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab \
python3 vm/lab.py --timeout 300 deploy --refresh-fixtures --compare-guest --linked \
  --base /tmp/rynit-lab/artix.current.qcow2 \
  --output /tmp/rynit-lab/artix.compare-current.qcow2

RYNIT_LAB_STATE=/tmp/rynit-lab \
RYNIT_BENCHMARK_RUNS=/tmp/rynit-lab/compare-runs \
python3 benchmarks/compare.py \
  --image /tmp/rynit-lab/artix.compare-current.qcow2 \
  --against dinit --pairs 30 --timeout 60
```

- [Paired distribution plot](distribution.svg)
- Paired samples
- Summary statistics
- Configuration, host details and image/kernel hashes
- All per-attempt serial and diagnostic logs
- Fixture deployment transcript
- Evidence checksums
