# Current-source Artix comparison: Rynit and Dinit

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Thirty alternating paired boots completed with no failed attempts. This used the same Artix test image used for the current runit comparison, with Rynit 0.1.0-53 and Dinit 0.23.0-1. Both managers used the same kernel, initramfs, console workload, direct-kernel measurement path and 4-vCPU/4-GiB QEMU 11.1.3 configuration on the host Ryzen 5 3600. Host cache state was uncontrolled. The 47-image chain hashes and hash-cache counts are in configuration.json; every serial trace, attempt record and paired sample is retained in raw/.

| Metric | Init | Median | Mean | Min–max | SD | P95 | Paired Rynit minus Dinit (95% median-rank interval) |
|---|---|---:|---:|---:|---:|---:|---:|
| Manager to workload ready (ms) | Rynit | 1,041.119 | 1,059.226 | 989.847–1,275.155 | 60.742 | 1,172.008 | -112.511 [-138.846, -70.670] |
|  | Dinit | 1,156.792 | 1,170.443 | 1,079.840–1,365.655 | 68.196 | 1,321.826 |  |
| Serial login ready (ms) | Rynit | 9,358.085 | 9,478.226 | 8,852.146–10,821.274 | 452.004 | 10,249.868 | -180.555 [-451.287, +253.065] |
|  | Dinit | 9,528.582 | 9,565.395 | 8,478.824–10,963.784 | 504.181 | 10,347.853 |  |
| PID 1 PSS (KiB) | Rynit | 1,607 | 1,590 | 1,546–1,617 | 29 | 1,617 | -1,299 [-1,342, -1,294] |
|  | Dinit | 2,902 | 2,898 | 2,791–2,914 | 22 | 2,913 |  |

Rynit reached the manager-ready marker sooner in 26/30 pairs; the paired median advantage was 112.511 ms and its 95% interval excludes zero. The login interval includes zero, so this comparison does not establish a login-readiness winner. Rynit PID 1 PSS was lower in all 30 pairs. This is evidence for this particular console service graph and deeply layered test image, not a general or desktop performance claim. P99 is omitted because 30 samples do not meet the benchmark's minimum of 100.

This run reused the Rynit/s6/OpenRC/runit comparison image, so the metadata-validated cache found 46 unchanged files and freshly hashed the changed top image (47-image chain total). See the [runit report](../matched-runit-r53/README.md) for the image's provisioning record. Summary statistics and all paired samples can be recomputed with `python3 benchmarks/compare.py --summarize-run benchmarks/results/matched-dinit-r53/raw`.

![Paired Rynit and Dinit distributions](distribution.svg)
