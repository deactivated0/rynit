# Rynit 0.1.0-58 versus Dinit: Artix console boot and shutdown

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Scope

This is a 30-pair alternating QEMU/KVM comparison on one persistent, flat Artix image. Both managers used the same Artix root, kernel, initramfs, 4 host-passthrough vCPUs, 4 GiB guest memory, and console workload: mounts, hostname, loopback, three supervised Unix socket workers, serial getty, and the workload-ready marker. Each guest then received its native poweroff command after the login prompt. The test used QEMU 11.1.3, disk cache `none`, and the Ryzen 5 3600 host running CachyOS kernel 7.3.4-1. Host cache state was uncontrolled; no cache eviction was performed.

The run completed all 30 pairs with zero failed Rynit or Dinit attempts. Every Rynit guest exited QEMU with status 0, reported an orderly (not forced) shutdown, remounted root read-only, and reported zero managed mounts remaining. Its shutdown time is measured from the common serial poweroff-request marker to the kernel poweroff line. Dinit's measurement uses the same markers and includes its Artix shutdown hooks and cleanup. These figures compare the observed native shutdown paths on this image; they do not imply that every machine or service configuration will behave the same way.

The complete serial logs, per-attempt diagnostics and JSON, samples, run configuration, and summary are retained in `raw/compare-20261214T084002Z-908744556/`. Verify the raw files from that directory with `sha256sum -c SHA256SUMS`. The paired observations are plotted in [paired-results.svg](paired-results.svg).

## Results

Paired values are Rynit minus Dinit; negative favors Rynit. The interval is a 95% median-rank interval.

| Metric | Rynit median | Dinit median | Paired median difference | 95% interval | Pairs where Rynit was lower |
|---|---:|---:|---:|---:|---:|
| Manager entry to workload ready (ms) | 122.379 | 213.861 | -75.952 | -118.676 to -19.144 | 21/30 |
| QEMU launch to serial login prompt (ms) | 3505.032 | 3508.683 | -15.679 | -364.442 to 249.543 | 15/30 |
| PID 1 PSS (KiB) | 1612.5 | 2897.5 | -1285.5 | -1290.0 to -1282.0 | 30/30 |
| Native poweroff request to kernel poweroff (ms) | 160.844 | 1539.745 | -1449.153 | -1774.672 to -1289.215 | 30/30 |

For this console fixture, Rynit's paired manager-to-ready median was lower and its interval excludes zero. The serial login comparison is inconclusive because its interval includes zero. Rynit used less PID 1 PSS in every pair. The measured native poweroff interval favored Rynit in all 30 pairs; because shutdown scripts and cleanup paths differ by init, interpret this as a result for these matched Artix configurations, not a universal shutdown ranking. This run does not measure graphical readiness, desktop boot, physical gaming, or GPU performance. No GPU test or passthrough was run.

The earlier boot-only flat-image comparison is retained separately at [`../current-r58-flat-dinit/`](../current-r58-flat-dinit/README.md); its timing must not be pooled with this run. The guest image and Dinit recovery environment remain on Games2.
