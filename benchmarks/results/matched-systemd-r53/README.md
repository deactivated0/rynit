# Current-source comparison: Rynit and systemd

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Thirty alternating paired boots completed with no failed attempts. Rynit 0.1.0-53 ran from an Arch Linux root filesystem with systemd 262.2-1. Both used the same Artix `7.3.8.artix1-1` kernel, initramfs, matched console workload, direct-kernel boot path, 4 vCPUs, 4 GiB RAM, and QEMU 11.1.3 on the Ryzen 5 3600 host. The separate Arch root is required because Artix does not support systemd as an init choice. Host cache state was uncontrolled. Provisioning output records installed package versions; configuration.json records the image, kernel and initramfs hashes. All paired samples and serial traces are retained in raw/.

| Metric | Init | Median | Mean | Min–max | SD | P95 | Paired Rynit minus systemd (95% median-rank interval) |
|---|---|---:|---:|---:|---:|---:|---:|
| Manager to workload ready (ms) | Rynit | 6.433 | 6.455 | 5.941–7.304 | 0.320 | 7.136 | -168.077 [-172.111, -166.620] |
|  | systemd | 174.533 | 175.758 | 168.907–185.963 | 4.769 | 185.732 |  |
| Serial login ready (ms) | Rynit | 2,232.434 | 2,232.272 | 2,208.255–2,270.114 | 15.829 | 2,267.111 | -164.449 [-174.373, -156.539] |
|  | systemd | 2,395.440 | 2,395.065 | 2,370.683–2,429.234 | 15.086 | 2,421.962 |  |
| PID 1 PSS (KiB) | Rynit | 1,639 | 1,622 | 1,555–1,661 | 36 | 1,659 | -12,205 [-12,251, -12,177] |
|  | systemd | 13,845 | 13,833 | 13,729–13,929 | 52 | 13,896 |  |

Rynit was lower on the manager-ready and login-ready measurements in all 30 pairs. PID 1 PSS was also lower in all pairs. These results describe this Arch-root/Artix-kernel VM workload; they do not establish an Artix systemd installation result, graphical desktop readiness, or physical game performance. P99 is omitted because 30 samples do not meet the benchmark's minimum of 100.

The Arch guest image is not included in the compact archive; its SHA-256 is `2b2d0a616424fd70518c58b5d285320521a6dbe111b39ed180b31701df8e8574`. The provisioning transcript and raw machine-readable results are retained. The [paired plot](distribution.svg) shows all measurements. Statistics can be recomputed with `python3 benchmarks/compare.py --summarize-run benchmarks/results/matched-systemd-r53/raw`.

The new systemd report replaces neither the older shutdown run nor other distributions' results. Physical Radeon RX 590 performance remains unmeasured.
