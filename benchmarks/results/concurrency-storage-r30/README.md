# PSI-aware concurrency: storage pressure, 30 matched pairs

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This study compares static four-job admission with the opt-in PSI-aware policy
for the same `schedule-lab.target` workload in Artix KVM while a background
worker performs synchronized filesystem writes. It is a scheduler-policy
study, not a comparison against another init system.

## Configuration

- Date: 2026-12-10
- Host: AMD Ryzen 5 3600, CachyOS kernel 7.3.4-1-cachyos
- Guest: Artix x86_64, QEMU 11.1.3, 4 vCPUs, 4096 MiB RAM
- Pressure profile: synchronized storage writes
- Attempts: 30 matched pairs, alternating policy order; 60 boots total
- Failures: 0
- Image SHA-256: `6186862cdd32819bed4951a5001f318a957ecf2fc86da9971163fa81ab144d7c`
- Host cache eviction: not controlled
- Raw results: `benchmarks/runs/concurrency-20261210T144004Z-680837888/`

## Results

Target-ready time, milliseconds:

| Policy | n | Median | Mean | Min | Max | SD | P95 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Static, 4 jobs | 30 | 1854.5 | 1870.6 | 1400 | 2371 | 310.9 | 2354 |
| PSI-aware, max 4 | 30 | 1967.0 | 1941.3 | 1347 | 2966 | 348.5 | 2519 |

The paired median difference (adaptive minus static) was **+53.0 ms**; the
bootstrap 95% interval was **-64.0 to +225.5 ms**. Adaptive was faster in 13
pairs and slower in 17. The observed minimum concurrency stayed at four for
both policies on every boot. This storage stimulus did not activate the
controller's CPU or memory PSI thresholds.

The interval includes zero and does not show a clear readiness-time difference.
This workload exercises storage contention, but it does not establish behavior
under memory pressure or a desktop workload. P99 is omitted because 30
observations do not support a stable tail estimate.

![Paired readiness-time differences, adaptive minus static](concurrency-storage.svg)

## Reproduction

```sh
python3 benchmarks/concurrency.py \
  --image vm/state/artix.concurrency-v3.qcow2 \
  --pairs 30 --pressure storage --jobs 4 --timeout 90
```

The raw directory contains configuration and image hashes, all 60 serial logs,
per-boot samples, and machine-generated summary statistics.
