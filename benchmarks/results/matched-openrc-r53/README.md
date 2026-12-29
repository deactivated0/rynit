# Current-source Artix comparison: Rynit and OpenRC

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Thirty alternating paired boots completed with no failed attempts. Both guests used the same Artix Linux 7.3.8-artix1-1 userspace, kernel, initramfs, console workload and direct-kernel measurement path. Rynit was 0.1.0-53; OpenRC was 0.64.4-1. The VM had 4 vCPUs and 4 GiB RAM, on QEMU 11.1.3 and the host Ryzen 5 3600. Host cache state was uncontrolled. The full configuration and 47-image QCOW2 chain are recorded in configuration.json. Every serial trace, attempt record, and paired sample is retained in raw/.

| Metric | Init | Median | Mean | Min–max | SD | P95 | Paired Rynit minus OpenRC (95% median-rank interval) |
|---|---|---:|---:|---:|---:|---:|---:|
| Manager to workload ready (ms) | Rynit | 1,098.817 | 1,113.456 | 996.351–1,344.476 | 87.416 | 1,329.537 | -932.664 [-992.868, -900.591] |
|  | OpenRC | 2,032.390 | 2,062.401 | 1,624.738–2,412.977 | 134.098 | 2,300.987 |  |
| Serial login ready (ms) | Rynit | 9,896.688 | 9,897.166 | 8,985.368–10,864.936 | 482.133 | 10,623.688 | -247.732 [-604.511, -86.480] |
|  | OpenRC | 10,166.351 | 10,221.574 | 9,369.353–11,524.233 | 424.504 | 10,842.278 |  |
| PID 1 PSS (KiB) | Rynit | 1,611 | 1,593 | 1,542–1,617 | 30 | 1,617 | +1,312 [+1,305, +1,314] |
|  | OpenRC | 298 | 298 | 293–303 | 3 | 302 |  |
| Aggregate supervisor PSS (KiB) | Rynit, 1 process | 1,611 | 1,593 | 1,542–1,617 | 30 | 1,617 | -773 [-781, -767] |
|  | OpenRC, 7 processes | 2,380 | 2,380 | 2,364–2,392 | 7 | 2,392 |  |

In this specific console workload, Rynit reached the workload-ready marker sooner in all 30 pairs. Its serial login readiness was lower in 22 pairs and higher in 8. Rynit used more memory in PID 1 alone, while the measured aggregate supervisor set used less memory. This is one Artix/KVM workload, not a universal speed claim or a desktop/game result. P99 is omitted because 30 samples do not meet the benchmark's minimum of 100 for a P99 estimate.

Reproduce from the checkout with the same disposable guest image:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-r142 \
RYNIT_BENCHMARK_RUNS=/tmp/rynit-runs-openrc-r53 \
python3 benchmarks/compare.py \
  --image /tmp/rynit-lab-r142/artix.compare-openrc-r53.qcow2 \
  --against openrc --pairs 30 --timeout 90
```

The QCOW2 image is intentionally not included in this compact archive. Its SHA-256 is `98a23d1d6a2d4d2d2ce875835b5932924906eaf7ed9cdc99cd3c1211b36a087b`; image-chain hashes are in the configuration file. Summary statistics and all paired samples can be independently recomputed with `python3 benchmarks/compare.py --summarize-run benchmarks/results/matched-openrc-r53/raw`.

![Paired Rynit and OpenRC distributions](distribution.svg)
