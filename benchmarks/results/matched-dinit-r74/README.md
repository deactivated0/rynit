# Current Rynit and Dinit comparison (30 matched pairs)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Setup

Rynit `0.1.0-37` and Dinit `0.23.0-1` ran the same Artix Linux guest, kernel, initramfs, service graph, four KVM vCPUs, 4 GiB memory and disposable VirtIO writes. The workload starts the same mount, hostname, loopback, serial getty and three Unix-socket workers. The readiness probe checks all worker replies and supervisor ancestry before getty. Boot order alternated across 30 pairs. This run measured workload readiness, login readiness and process memory; it did not measure shutdown.

Host: AMD Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`, QEMU 11.1.3/KVM. Host cache eviction and other activity were uncontrolled. The comparison used a 40-image QCOW2 backing chain, so its absolute timings are sensitive to that development disk layout. The summary retains the full chain names and hashes. Treat this run as the current-source layered-image result; the earlier flattened-image study is a separate experiment.

## Results

All 30 pairs completed with no failed attempts.

| Metric | Rynit median | Dinit median | Paired median (Rynit − Dinit) |
| --- | ---: | ---: | ---: |
| Manager entry to service readiness | 1,373.3 ms | 1,352.0 ms | +25.4 ms |
| QEMU launch to login prompt | 10,875.4 ms | 10,771.7 ms | +275.5 ms |
| PID 1 RSS | 3,112 KiB | 4,274 KiB | −1,158 KiB |
| PID 1 PSS | 1,671.5 KiB | 2,991.5 KiB | −1,312.5 KiB |

The 95% median-rank interval for manager-to-ready time was **−15.6 to +63.5 ms**; this run does not establish a readiness winner. Its login-ready interval was **−314.3 to +582.0 ms**, also spanning zero. Rynit had lower PID 1 PSS in all 30 pairs. The comparison observed one supervisor process per manager. No shutdown result was collected in this run.

## Reproduction and raw evidence

```sh
python vm/lab.py --timeout 300 deploy --compare-guest --linked \
  --base vm/state/artix.cli-reload-r74.qcow2 \
  --output vm/state/artix.compare-r75.qcow2
python benchmarks/compare.py --image vm/state/artix.compare-r75.qcow2 \
  --against dinit --pairs 30 --timeout 45
python benchmarks/compare_plot.py \
  benchmarks/runs/compare-20261211T104224Z-866875533/samples.json \
  benchmarks/results/matched-dinit-r74/distribution.svg
```

- [Paired plot](distribution.svg)
- Summary statistics
- Configuration, host details and disk-chain hashes
- All paired samples
- All 60 raw serial traces and per-attempt JSON
- Guest package setup trace with Dinit version
