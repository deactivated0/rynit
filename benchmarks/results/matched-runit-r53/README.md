# Current-source Artix comparison: Rynit and runit

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Thirty alternating paired boots completed with no failed attempts. Both guests used the same Artix Linux 7.3.8-artix1-1 userspace, kernel, initramfs, console workload and direct-kernel measurement path. Rynit was 0.1.0-53; runit was 2.3.1-2. The VM had 4 vCPUs and 4 GiB RAM, on QEMU 11.1.3 and the host Ryzen 5 3600. Host cache state was uncontrolled. The full configuration and 47-image QCOW2 chain are recorded in configuration.json. Every serial trace, attempt record, and paired sample is retained in raw/.

| Metric | Init | Median | Mean | Min–max | SD | P95 | Paired Rynit minus runit (95% median-rank interval) |
|---|---|---:|---:|---:|---:|---:|---:|
| Manager to workload ready (ms) | Rynit | 1,050.359 | 1,051.182 | 959.473–1,171.670 | 39.680 | 1,096.930 | +483.854 [+473.061, +504.122] |
|  | runit | 561.807 | 565.670 | 530.695–626.902 | 24.881 | 616.543 |  |
| Serial login ready (ms) | Rynit | 9,298.164 | 9,369.199 | 8,082.318–11,171.882 | 572.835 | 10,127.806 | +499.972 [+208.402, +725.349] |
|  | runit | 8,709.738 | 8,814.898 | 7,897.000–10,007.100 | 598.667 | 9,985.508 |  |
| PID 1 PSS (KiB) | Rynit | 1,609 | 1,588 | 1,543–1,618 | 32 | 1,617 | +958 [+899, +959] |
|  | runit | 652 | 652 | 648–656 | 2 | 656 |  |
| Aggregate supervisor PSS (KiB) | Rynit, 1 process | 1,609 | 1,588 | 1,543–1,618 | 32 | 1,617 | -466 [-521, -460] |
|  | runit, 7 processes | 2,073 | 2,072 | 2,057–2,085 | 6 | 2,081 |  |

In this specific workload, runit reached the manager-ready marker sooner in all 30 pairs. Its median advantage was 483.854 ms (95% median-rank interval 473.061–504.122 ms). Serial login readiness also favored runit at the paired median by 499.972 ms; Rynit was slower in 23 pairs and faster in 7. Rynit used more memory in PID 1 alone but less in the measured aggregate supervisor set. This is one Artix/KVM workload and does not establish general performance. P99 is omitted because 30 samples do not meet the benchmark's minimum of 100 for a P99 estimate.

A separate three-pair Rynit unit-timing diagnostic showed manager initialization at a 316 ms median, followed by later starts/readiness for loopback, mounts, and dependent workers. It did not isolate the cause, and its observed process runtimes include PID 1 reaping delay. See the [diagnostic trace report](profile/README.md).

Reproduce from the checkout with the same disposable guest image:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-r142 \
RYNIT_BENCHMARK_RUNS=/tmp/rynit-runs-runit-r53 \
python3 benchmarks/compare.py \
  --image /tmp/rynit-lab-r142/artix.compare-runit-r53.qcow2 \
  --against runit --pairs 30 --timeout 90
```

The QCOW2 image is intentionally not included in this compact archive. Its SHA-256 is `d48d324b5ff57f0793143cdcc881f4ed6d4239a47aa1b6929199205127a064cd`; image-chain hashes are in the configuration file. Summary statistics and all paired samples can be independently recomputed with `python3 benchmarks/compare.py --summarize-run benchmarks/results/matched-runit-r53/raw`.

![Paired Rynit and runit distributions](distribution.svg)
