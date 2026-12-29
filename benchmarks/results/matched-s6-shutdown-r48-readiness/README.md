# Matched Rynit/s6 boot and shutdown run (Artix KVM, Rynit 0.1.0-48)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This current-source 30-pair run uses the corrected readiness gate and a separate machine-readable serial channel. It waits for mounts, hostname, loopback setup, three supervised workers, and an active serial getty, then requests native poweroff. Rynit shutdown is checked for orderly completion, a read-only root, and no remaining managed mounts.

## Method

- 30 alternating Rynit/s6 pairs on one Artix image, with 4 vCPUs and 4096 MiB RAM and a shared kernel/initramfs.
- s6 uses the Artix s6-rc and s6-linux-init packages. Its measured poweroff duration therefore includes s6-linux-init.
- QEMU snapshots were used; host cache eviction was not controlled. Host: Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`; QEMU 11.1.3. Guest kernel: Artix `7.3.8-artix1-1`.
- All 30 pairs completed with no failed attempts.

## Results

| Metric | Rynit median (mean, min–max, SD, P95) | s6 median (mean, min–max, SD, P95) | Paired Rynit − s6 median (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload-ready marker (ms) | 16.462 (18.795, 14.615–29.141, 4.216, 24.580) | 39.018 (38.893, 36.992–40.797, 0.971, 40.664) | −21.926 (−23.410 to −16.865) |
| Serial login readiness (ms) | 2293.794 (2299.652, 2266.746–2382.152, 22.537, 2339.668) | 2302.395 (2307.425, 2279.660–2426.315, 26.477, 2340.552) | −11.476 (−21.320 to −2.672) |
| Shutdown to kernel poweroff (ms) | 14.979 (16.518, 10.911–47.135, 6.516, 22.066) | 3038.501 (3039.735, 3033.189–3049.881, 4.191, 3049.284) | −3024.212 (−3025.914 to −3021.686) |
| PID 1 PSS (KiB) | 1554 (1561, 1488–1616, 26.874, 1616) | 563 (563, 556–566, 2.944, 566) | +990 (+987 to +997) |
| Aggregate supervisor PSS (KiB) | 1554 (1561, 1488–1616, 26.874, 1616) | 4228 (4229, 4209–4255, 9.912, 4248) | −2674 (−2681 to −2667) |

The login-readiness paired interval favors Rynit for this workload. Rynit PID 1 alone used 990 KiB more PSS, while the complete s6 supervisor tree used 2,674 KiB more aggregate PSS at the paired median. Rynit poweroff was about 3.02 seconds faster at the median; s6's interval includes its s6-linux-init shutdown path. All Rynit shutdowns completed orderly with the root read-only and zero managed mounts remaining. This does not establish a general shutdown result for other storage or hardware.

## Reproduction and raw evidence

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm \
RYNIT_BENCHMARK_RUNS=$HOME/.cache/rynit-vm/benchmark-runs \
python3 benchmarks/compare.py \
  --image $HOME/.cache/rynit-vm/artix.compare-s6-r48-diagnostics.qcow2 \
  --against s6 --pairs 30 --timeout 120 --shutdown --unit-timings
```

- `configuration.json`, `samples.json`, and `summary.json` retain the setup, every pair, and statistics. `raw/` contains attempt JSON, console logs, and diagnostic serial records.
- Image SHA-256: `63f2aed36c64a014e699a5df0de54ccc3a11374eaaedd94313210d2328455cf1`; kernel and initramfs hashes are in `configuration.json`.
- The comparison validates native Artix service activation and shutdown in a disposable QEMU/KVM guest.
