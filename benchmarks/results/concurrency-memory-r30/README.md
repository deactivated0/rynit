# PSI-aware concurrency: memory pressure, 30 matched pairs

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This study compares static four-job admission with the opt-in PSI-aware policy
for the same `schedule-lab.target` workload in Artix KVM. A single background
worker allocates and touches 512 MiB in a service cgroup limited by
`MemoryHigh=256M` and `MemoryMax=768M`. Each boot records the global memory PSI
`some total` counter delta from pressure-worker start to immediately after
target readiness.
All 60 runs had a positive memory PSI delta, confirming that memory stalls were
present. This is a scheduler-policy study, not a comparison against another
init system.

## Configuration

- Date: 2026-12-10
- Host: AMD Ryzen 5 3600, CachyOS kernel 7.3.4-1-cachyos
- Guest: Artix x86_64, QEMU 11.1.3, 4 vCPUs, 4096 MiB RAM
- Pressure profile: bounded anonymous memory pressure
- Attempts: 30 matched pairs, alternating policy order; 60 boots total
- Failures: 0; all boots reached synchronized shutdown
- Image SHA-256: `ed21ecdba628f50f480c2eef858385e52bc424348236793e8c2f92f69a746a3d`
- Host cache eviction: not controlled
- Raw results: `benchmarks/runs/concurrency-20261210T151235Z-375741670/`

## Results

Target-ready time, milliseconds:

| Policy | n | Median | Mean | Min | Max | SD | P95 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Static, 4 jobs | 30 | 1923.0 | 1958.3 | 1384 | 2853 | 295.6 | 2306 |
| PSI-aware, max 4 | 30 | 1867.0 | 1966.8 | 1608 | 3220 | 319.5 | 2448 |

The paired median difference (adaptive minus static) was **-67.0 ms**; the
bootstrap 95% interval was **-167.0 to +161.0 ms**. Adaptive was faster in 18
pairs and slower in 12. It reached a one-job minimum in all 30 runs; static
remained at four.

Across the 60 boots, the global memory PSI `some` total delta had a median of
746,818 μs, a mean of 788,594 μs, and a range of 370,407 to 1,696,161 μs. This
confirms that the workload generated measurable memory stalls. The readiness
interval still includes zero, so this study does not establish a consistent
boot-time benefit. Static concurrency remains the default. P99 is omitted
because 30 observations do not support a stable tail estimate.

![Paired readiness-time differences, adaptive minus static](concurrency-memory.svg)

## Reproduction

```sh
python3 benchmarks/concurrency.py \
  --image vm/state/artix.concurrency-v8.qcow2 \
  --pairs 30 --pressure memory --jobs 4 --timeout 90
```

The raw directory contains configuration and image hashes, all 60 serial logs,
per-boot timings and memory PSI deltas, and machine-generated summary
statistics.
