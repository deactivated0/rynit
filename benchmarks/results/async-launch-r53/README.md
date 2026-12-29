# Current-image synchronous/asynchronous launch comparison

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Thirty alternating paired Artix boots compared the installed Rynit build's synchronous and event-driven asynchronous process-launch modes on the same r53 runit fixture image. The run used Rynit 0.1.0-53, 4 host-passthrough vCPUs, 4 GiB RAM, QEMU 11.1.3, and the Artix 7.3.8-artix1-1 kernel. Host cache state was uncontrolled. All attempts completed. The image-chain hash is in configuration.json; every trace and paired record is retained in raw/.

| Metric | Sync median | Async median | Paired sync minus async (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload ready | 1,060.155 ms | 1,036.070 ms | +27.283 ms [-4.456, +58.755] |
| Serial login ready | 9,160.193 ms | 9,231.902 ms | -149.278 ms [-429.114, +187.452] |
| PID 1 PSS | 1,615 KiB | 1,615 KiB | +4.5 KiB [+2, +56] |

Neither readiness interval establishes a winner. Async was faster on the manager-ready measure's unpaired medians, but the paired interval crosses zero and async was slower in 18/30 pairs. The login interval also crosses zero. Keep synchronous launch as the default; this run does not show that switching to async would resolve Rynit's slower marker in the separate runit comparison. P99 is omitted because 30 samples do not meet the benchmark's minimum of 100.

Reproduce with:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-r142 \
RYNIT_BENCHMARK_RUNS=/tmp/rynit-launch-r53 \
python3 benchmarks/compare.py \
  --image /tmp/rynit-lab-r142/artix.compare-runit-r53.qcow2 \
  --launch --pairs 30 --timeout 90
```

The QCOW2 image is not included in the compact report. Its SHA-256 is `d48d324b5ff57f0793143cdcc881f4ed6d4239a47aa1b6929199205127a064cd`. Summary and paired samples can be recomputed with `python3 benchmarks/compare.py --summarize-run benchmarks/results/async-launch-r53/raw`.

![Paired synchronous and asynchronous launch distributions](distribution.svg)
