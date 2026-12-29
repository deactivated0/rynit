# PSI-aware concurrency: CPU pressure, 30 matched pairs

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This run measures Rynit's static four-job admission against the opt-in PSI-aware
admission policy for the same `schedule-lab.target` workload in Artix KVM. It is
a scheduler-policy study, not a comparison against another init system.

## Configuration

- Date: 2026-12-10
- Host: AMD Ryzen 5 3600, CachyOS kernel 7.3.4-1-cachyos
- Guest: Artix x86_64, QEMU 11.1.3, 4 vCPUs, 4096 MiB RAM
- Pressure profile: four CPU arithmetic workers
- Attempts: 30 matched pairs, alternating policy order; 60 boots total
- Failures: 0
- Image: `vm/state/artix.concurrency-v3.qcow2`
- Image SHA-256: `6186862cdd32819bed4951a5001f318a957ecf2fc86da9971163fa81ab144d7c`
- Host cache eviction: not controlled
- Raw results: `benchmarks/runs/concurrency-20261210T141459Z-238086496/`

## Results

Target-ready time, milliseconds:

| Policy | n | Median | Mean | Min | Max | SD | P95 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Static, 4 jobs | 30 | 2015.5 | 2053.3 | 1463 | 3208 | 340.9 | 2504 |
| PSI-aware, max 4 | 30 | 1961.5 | 2057.4 | 1504 | 2728 | 324.0 | 2710 |

The paired median difference (adaptive minus static) was **+11.0 ms**; the
bootstrap 95% interval was **-140.5 to +185.5 ms**. Adaptive was faster in 14
pairs and slower in 16. Every adaptive boot reduced the observed minimum
startup cap to one job; static remained at four.

This run shows that the controller reacts to the injected CPU pressure. It does
not show a repeatable readiness-time improvement: the paired interval includes
zero, and the difference is small relative to run-to-run variation. Static
concurrency therefore remains the default. These guest readiness measurements
do not establish a general boot advantage or predict desktop or gaming behavior.
P99 is omitted because 30 observations do not support a stable tail estimate.

![Paired readiness-time differences, adaptive minus static](concurrency-cpu.svg)

## Reproduction

```sh
python3 benchmarks/concurrency.py \
  --image vm/state/artix.concurrency-v3.qcow2 \
  --pairs 30 --pressure cpu --jobs 4 --timeout 90
```

The raw directory contains configuration and image hashes, all 60 serial logs,
per-boot samples, and machine-generated summary statistics.
