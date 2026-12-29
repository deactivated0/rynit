# Matched Rynit/s6 readiness run (Artix KVM, Rynit 0.1.0-48)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This current-source 30-pair run uses the corrected readiness fixture. The measurement record waits for mounts, hostname, loopback setup, three supervised workers, and an active serial getty. Earlier matched comparisons emitted their record before getty was active and are retained only as worker-ready measurements; this run supersedes them for readiness comparisons.

## Method

- 30 alternating Rynit/s6 pairs on a single Artix Linux image, 4 vCPUs and 4096 MiB RAM, with the same kernel and initramfs.
- Rynit and s6 use native definitions for a shared console workload with three Unix socket workers. s6 aggregate supervisor memory includes all 18 measured supervisor processes.
- QEMU snapshots were used; host cache eviction was not controlled. The host was a Ryzen 5 3600 on CachyOS kernel `7.3.4-1-cachyos`; QEMU was 11.1.3. Guest kernel was Artix `7.3.8-artix1-1`.
- All 30 pairs completed. Pair order alternated.

## Results

| Metric | Rynit median (mean, min–max, SD, P95) | s6 median (mean, min–max, SD, P95) | Paired Rynit − s6 median (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload-ready marker (ms) | 15.148 (21.965, 14.274–188.337, 31.532, 23.640) | 38.843 (40.278, 37.223–70.697, 6.251, 51.623) | **−23.647** (−23.919 to −22.837) |
| Serial login readiness (ms) | 2270.571 (2277.950, 2249.522–2433.194, 36.301, 2365.719) | 2284.740 (2300.681, 2248.216–2719.859, 81.967, 2335.686) | **−17.000** (−33.342 to −8.001) |
| PID 1 PSS (KiB) | 1552 (1558, 1548–1618, 19.597, 1616) | 563 (563, 557–566, 2.710, 566) | +990 (+987 to +991) |
| Aggregate supervisor PSS (KiB) | 1552 (1558, 1548–1618, 19.597, 1616) | 4225 (4225, 4201–4237, 8.774, 4237) | −2671 (−2678 to −2668) |
| Supervisor process count | 1 | 18 | −17 |

Rynit had a lower workload-ready marker in 29 of 30 pairs and a lower serial login time in 22 of 30 pairs. The median login difference favors Rynit and its interval excludes zero for this VM workload. Rynit PID 1 alone used about 990 KiB more PSS than s6; counting all supervisors, Rynit used about 2.61 MiB less PSS. A 188 ms Rynit outlier is retained. This is one small console workload, not a full desktop, contention, native-host, or gaming comparison.

## Reproduction and raw evidence

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm \
RYNIT_BENCHMARK_RUNS=$HOME/.cache/rynit-vm/benchmark-runs \
python3 benchmarks/compare.py \
  --image $HOME/.cache/rynit-vm/artix.compare-s6-r48-readiness.qcow2 \
  --against s6 --pairs 30 --timeout 90 --unit-timings
```

- `configuration.json`, `samples.json`, and `summary.json` record the setup, every pair, and the descriptive statistics.
- `raw/` contains all attempt JSON and serial logs.
- The image SHA-256 is `ed7fceb60909b9978cb2e679ba8d3cbd7dd562813c4a846200d1a447ac6cbc39`; its image chain and the kernel/initramfs hashes are in `configuration.json`.
- Fixture dependency tests cover s6 generation. Artix runtime validation covers all 30 pairs.
