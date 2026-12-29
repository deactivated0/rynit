# CPU topology policy under synthetic frame contention

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This experiment compares the Ryzen 5 3600's 12-logical-CPU mask (`0-11`) with the opt-in one-thread-per-core mask (`0-5`). A C workload runs one frame-like fixed-iteration CPU loop beside continuously busy worker threads. Each process is constrained with `taskset`; no host service, cgroup, scheduler setting, governor, or boot configuration was changed.

This is a CPU scheduling experiment, not a game, GPU, or FPS test. It does not establish gaming results. It helps assess the risk of automatically restricting a game to one thread per physical core.

## Results

Thirty randomized-order pairs were run for each worker count. Values below are medians across runs of each run's frame-time percentile. Paired differences are physical-core-only minus all-logical; intervals are 95% bootstrap intervals for the median paired difference.

| Busy workers + frame thread | Metric | All logical | One per physical core | Paired median difference | 95% interval | Physical mask higher |
|---:|---|---:|---:|---:|---:|---:|
| 6 + 1 | P50 | 0.719 ms | 0.721 ms | +0.001 ms | -0.001 to +0.002 ms | 19/30 |
| 6 + 1 | P95 | 0.728 ms | 2.323 ms | +1.559 ms | +1.384 to +1.586 ms | 30/30 |
| 6 + 1 | P99 | 0.737 ms | 2.376 ms | +1.618 ms | +1.603 to +1.730 ms | 30/30 |
| 5 + 1 | P50 | 0.720 ms | 0.720 ms | -0.0004 ms | -0.0009 to +0.0001 ms | 11/30 |
| 5 + 1 | P95 | 0.729 ms | 0.728 ms | -0.0005 ms | -0.0063 to +0.0007 ms | 14/30 |
| 5 + 1 | P99 | 0.739 ms | 0.734 ms | -0.0025 ms | -0.0150 to +0.0019 ms | 12/30 |

With six workers plus the main frame thread, the physical-core mask exposes six logical CPUs to seven runnable threads. Its P95/P99 was higher in every pair. With five workers, six total threads fit the six-CPU mask; all paired intervals cross zero and do not establish a winner. This supports keeping the physical-core policy opt-in rather than applying it automatically. Real games have different worker counts, GPU waits, and scheduling behavior, so neither scenario predicts a game's results.

The three-pair pilot is retained separately and excluded from these summaries.

## Configuration and limits

- CPU: AMD Ryzen 5 3600, 6 cores / 12 threads; sibling groups `0,6` through `5,11`.
- Allowed mask: `0-11`; one-per-core mask: `0-5`.
- Kernel: `7.3.4-1-cachyos`.
- Workload: 400 fixed-iteration frames per run, 750,000 integer iterations per frame, either five or six continuously busy workers.
- Pair order: seeded and randomized; seed `20261212`.
- Compiler: host GCC with `-O2 -std=c11 -pthread -Wall -Wextra -Werror`; no CPU-specific target.
- Host background load and frequency changes were uncontrolled. These results describe only this workload and machine.

The raw pair/run/frame observations, including the pilot, are in the JSON files alongside this report. The reproducible driver and C workload are `benchmarks/cpu_topology.py` and `benchmarks/cpu_topology_probe.c`.

## Reproduce

```sh
python3 benchmarks/cpu_topology.py --pairs 30 --frames 400 \
  --iterations 750000 --workers 6 \
  --output /path/to/six-workers.json
python3 benchmarks/cpu_topology.py --pairs 30 --frames 400 \
  --iterations 750000 --workers 5 \
  --output /path/to/five-workers.json
```

`taskset` and GCC must already be installed. The script compiles into a temporary directory and removes it on exit. It changes affinity only on benchmark subprocesses.
