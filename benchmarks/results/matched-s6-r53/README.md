# Current-source Artix comparison: Rynit and s6

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Thirty alternating paired boots completed with no failed attempts. The guests used the same Artix Linux 7.3.8-artix1-1 base, kernel, QEMU settings, console service workload and direct-kernel measurement path. Rynit was 0.1.0-53; the reference used s6-linux-init 1.2.0.2, s6 2.15.1.1 and s6-rc 0.8.0.2. The VM had 4 vCPUs and 4 GiB RAM, on QEMU 11.1.3 and the host's Ryzen 5 3600. Host cache state was uncontrolled. The QCOW2 chain, kernel and initramfs hashes and full configuration are in configuration.json; every per-attempt serial log, diagnostics record and sample is retained in raw/.

| Metric | Init | Median | Mean | Min–max | SD | P95 | Paired Rynit minus s6 (95% median-rank interval) |
|---|---|---:|---:|---:|---:|---:|---:|
| Manager to workload ready (ms) | Rynit | 1,051.717 | 1,334.931 | 992.666–8,491.913 | 1,358.077 | 1,648.783 | +6.066 [-10.726, +55.019] |
|  | s6 | 1,036.642 | 1,052.459 | 981.704–1,212.358 | 56.623 | 1,157.666 |  |
| Serial login ready (ms) | Rynit | 9,561.496 | 11,095.345 | 8,731.231–45,687.160 | 6,812.421 | 19,770.331 | +258.449 [-174.930, +582.037] |
|  | s6 | 9,495.973 | 9,410.796 | 8,456.547–10,325.355 | 435.964 | 10,149.391 |  |
| PID 1 PSS (KiB) | Rynit | 1,607 | 1,584 | 1,540–1,619 | 32 | 1,615 | +1,043 [+985, +1,045] |
|  | s6 | 564 | 564 | 562–569 | 2 | 568 |  |
| Aggregate supervisor PSS (KiB) | Rynit, 1 process | 1,607 | 1,584 | 1,540–1,619 | 32 | 1,615 | -2,658 [-2,704, -2,653] |
|  | s6, 18 processes | 4,260 | 4,261 | 4,237–4,285 | 10 | 4,279 |  |

There is no clear readiness winner in this workload: both paired readiness intervals cross zero. Rynit used more memory in PID 1 alone, while the measured aggregate supervisor set was smaller. The Rynit login-ready maximum was 45.687 seconds, and its manager-ready maximum was 8.492 seconds; these observations remain in the raw samples and explain the large Rynit means and tails. s6's corresponding maxima were 10.325 seconds and 1.212 seconds. No samples were removed. The comparison does not test graphical desktop readiness, shutdown, systemd, or game/GPU performance, and it does not establish that either init is generally faster. P99 is omitted because this 30-sample design does not support a stable tail estimate under the benchmark's quantile policy.

Reproduce from the project checkout with the recorded comparison image and harness:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-r142 \
RYNIT_BENCHMARK_RUNS=/tmp/rynit-runs-r53 \
python3 benchmarks/compare.py \
  --image /tmp/rynit-lab-r142/artix.compare-s6-r53.qcow2 \
  --against s6 --pairs 30 --timeout 90
```

The image is a disposable VM artifact and is intentionally not included in this compact evidence archive. Its SHA-256 is `ade3338b609f0746e6c66e8c742c1aeee620806060de96dd51a25bd1b3b7c50b`; the root and image chain hashes are recorded in the configuration file. Summary statistics are in summary.json, with all 30 paired observations in samples.json.

![Paired Rynit and s6 distributions](distribution.svg)
