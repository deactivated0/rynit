# PSI-aware concurrency: idle boot, 30 matched pairs

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This study compares static four-job admission with the opt-in PSI-aware policy
for the same `schedule-lab.target` workload in Artix KVM, without injected
background pressure. It is a scheduler-policy study, not a comparison against
another init system.

## Configuration

- Date: 2026-12-10
- Host: AMD Ryzen 5 3600, CachyOS kernel 7.3.4-1-cachyos
- Guest: Artix x86_64, QEMU 11.1.3, 4 vCPUs, 4096 MiB RAM
- Pressure profile: idle
- Attempts: 30 matched pairs, alternating policy order; 60 boots total
- Failures: 0
- Image SHA-256: `6186862cdd32819bed4951a5001f318a957ecf2fc86da9971163fa81ab144d7c`
- Host cache eviction: not controlled
- Raw results: `benchmarks/runs/concurrency-20261210T142810Z-162597751/`

## Results

Target-ready time, milliseconds:

| Policy | n | Median | Mean | Min | Max | SD | P95 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Static, 4 jobs | 30 | 1782.0 | 1824.2 | 1283 | 2509 | 317.9 | 2283 |
| PSI-aware, max 4 | 30 | 1833.5 | 1824.3 | 1337 | 2540 | 259.3 | 2266 |

The paired median difference (adaptive minus static) was **+39.5 ms**; the
bootstrap 95% interval was **-238.0 to +227.5 ms**. Adaptive was faster in 15
pairs and slower in 15. The observed minimum concurrency stayed at four for
both policies on every boot.

The interval includes zero and the observed effect is small relative to
run-to-run variation. This run finds no clear idle readiness penalty or benefit
from enabling PSI-aware admission. It does not establish desktop or gaming
behavior. P99 is omitted because 30 observations do not support a stable tail
estimate.

![Paired readiness-time differences, adaptive minus static](concurrency-idle.svg)

## Reproduction

```sh
python3 benchmarks/concurrency.py \
  --image vm/state/artix.concurrency-v3.qcow2 \
  --pairs 30 --pressure idle --jobs 4 --timeout 90
```

The raw directory contains configuration and image hashes, all 60 serial logs,
per-boot samples, and machine-generated summary statistics.
