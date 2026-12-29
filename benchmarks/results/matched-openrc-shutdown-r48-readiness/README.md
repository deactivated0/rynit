# Matched Rynit/OpenRC boot and shutdown run (Artix KVM, Rynit 0.1.0-48)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This current-source 30-pair run uses the corrected readiness gate and a dedicated QEMU serial channel for timing records. The gate requires mounts, hostname, loopback setup, three supervised workers, and active serial getty. Native poweroff follows readiness. Rynit runs are checked for orderly shutdown, a read-only root, and no remaining managed mounts.

## Method

- 30 alternating Rynit/OpenRC pairs on one Artix image with 4 vCPUs and 4096 MiB RAM, sharing the same kernel and initramfs.
- OpenRC is installed in Artix and uses native service scripts and runlevels.
- QEMU snapshots were used; host cache eviction was not controlled. Host: Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`; QEMU 11.1.3. Guest kernel: Artix `7.3.8-artix1-1`.
- All 30 pairs completed with no failed attempts.
- Shutdown time runs from the host poweroff request to the guest kernel power-down marker.

## Results

| Metric | Rynit median (mean, min–max, SD, P95) | OpenRC median (mean, min–max, SD, P95) | Paired Rynit − OpenRC median (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload-ready marker (ms) | 15.497 (18.254, 14.399–29.301, 4.225, 26.323) | 132.488 (133.734, 120.667–152.002, 8.298, 151.444) | −114.552 (−119.998 to −112.045) |
| Serial login readiness (ms) | 2289.469 (2293.418, 2271.478–2396.816, 21.389, 2312.828) | 2370.223 (2369.687, 2342.132–2402.732, 14.478, 2399.311) | −76.023 (−84.716 to −70.410) |
| Shutdown to kernel poweroff (ms) | 15.178 (15.600, 11.276–23.575, 3.002, 20.130) | 763.199 (763.856, 738.028–801.075, 14.009, 785.855) | −748.924 (−754.487 to −741.706) |
| PID 1 PSS (KiB) | 1556 (1560, 1486–1618, 38.130, 1617) | 278 (278, 271–283, 3.249, 283) | +1278 (+1274 to +1285) |
| Aggregate supervisor PSS (KiB) | 1556 (1560, 1486–1618, 38.130, 1617) | 2589 (2587, 2570–2598, 7.310, 2597) | −1033 (−1037 to −1019) |

The paired intervals favor Rynit for the workload-ready marker, login readiness, shutdown time and aggregate supervisor memory in this workload. Rynit PID 1 by itself used 1,278 KiB more PSS than OpenRC PID 1. All Rynit shutdowns completed orderly with the root read-only and no managed mounts remaining. This is one Artix VM workload, not a general shutdown result for every filesystem or hardware configuration.

## Reproduction and raw evidence

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm \
RYNIT_BENCHMARK_RUNS=$HOME/.cache/rynit-vm/benchmark-runs \
python3 benchmarks/compare.py \
  --image $HOME/.cache/rynit-vm/artix.compare-openrc-r48-diagnostics.qcow2 \
  --against openrc --pairs 30 --timeout 120 --shutdown --unit-timings
```

- `configuration.json`, `samples.json`, and `summary.json` retain the environment and every pair; `raw/` includes per-attempt JSON, serial logs and diagnostic records.
- Image SHA-256: `f4c179f0492beaab8013a4b120035b1c49cfe7382f00f746ec3d1bd56b80828e`; image chain and kernel/initramfs hashes are in `configuration.json`.
- The same Artix VM package validates Rynit and native OpenRC boot and shutdown behavior.
