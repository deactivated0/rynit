# Current-source Rynit and Dinit boot and shutdown comparison

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Setup

Rynit `0.1.0-37` and Dinit `0.23.0-1` ran the same Artix Linux guest, kernel, initramfs, service graph, four KVM vCPUs, 4 GiB memory and disposable VirtIO writes. The workload started matching mount, hostname, loopback, serial getty and three Unix-socket workers. Readiness required replies from all workers and verified supervisor ancestry. Boot order alternated across 30 pairs. After workload and login readiness, the harness requested native poweroff and measured through the guest kernel poweroff marker.

Host: AMD Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`, QEMU 11.1.3/KVM. Host cache eviction and other activity were uncontrolled. The comparison used a 40-image QCOW2 backing chain, so absolute timings are sensitive to that development disk layout. The full chain names and hashes are in the configuration record. This current-source layered-image run is separate from the earlier flattened-image study.

## Results

All 30 pairs completed with no failed boot or shutdown attempts. Every Rynit run recorded an orderly, non-forced shutdown with root read-only and no managed mounts remaining. Every Dinit trace reached its filesystem unmount and root read-only steps before kernel poweroff.

| Metric | Rynit median | Dinit median | Paired median (Rynit − Dinit) | 95% median-rank interval |
| --- | ---: | ---: | ---: | ---: |
| Manager entry to service readiness | 1,370.2 ms | 1,351.9 ms | +2.3 ms | −23.0 to +51.2 ms |
| QEMU launch to login prompt | 11,519.4 ms | 11,261.0 ms | +311.1 ms | −326.6 to +780.1 ms |
| PID 1 RSS | 3,112 KiB | 4,272 KiB | −1,160 KiB | −1,176 to −1,152 KiB |
| PID 1 PSS | 1,654 KiB | 2,989 KiB | −1,322 KiB | −1,335 to −1,316 KiB |
| Request to kernel poweroff | 165.2 ms | 1,907.4 ms | −1,738.3 ms | −1,813.1 to −1,575.8 ms |

The readiness and login intervals span zero, so this workload establishes no boot-readiness winner. Rynit had lower PID 1 PSS in all 30 pairs. Rynit also reached kernel poweroff sooner in all 30 pairs for this tested service graph. The 30-sample report includes mean, minimum, maximum, standard deviation and P95 in the raw summary; P99 is omitted because 30 observations do not support a useful 99th-percentile estimate. These VM results do not establish shutdown performance for other service graphs or physical systems.

## Reproduction and raw evidence

```sh
python benchmarks/compare.py --image vm/state/artix.compare-r75.qcow2 \
  --against dinit --pairs 30 --timeout 60 --shutdown
python benchmarks/compare_plot.py \
  benchmarks/runs/compare-20261211T110103Z-670287461/samples.json \
  benchmarks/results/matched-dinit-shutdown-r75/distribution.svg
```

- [Paired boot, memory and poweroff plot](distribution.svg)
- Summary statistics
- Configuration, host details and disk-chain hashes
- All paired samples
- All 60 raw serial traces and per-attempt JSON
- Guest package setup trace with Dinit version
