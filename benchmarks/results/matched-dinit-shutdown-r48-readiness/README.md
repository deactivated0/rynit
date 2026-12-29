# Matched Rynit/Dinit boot and shutdown run (Artix KVM, Rynit 0.1.0-48)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This current-source 30-pair run uses the corrected readiness gate and isolated machine-readable serial channel. The marker follows mounts, hostname, loopback setup, three supervised workers, and active serial getty. It then requests native poweroff and checks that Rynit completes orderly shutdown with the root filesystem read-only and no managed mounts remaining.

## Method

- 30 alternating Rynit/Dinit pairs on one Artix Linux image, 4 vCPUs and 4096 MiB RAM, same kernel/initramfs.
- QEMU snapshots were used; host cache eviction was not controlled. Host: Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`; QEMU 11.1.3. Guest kernel: Artix `7.3.8-artix1-1`.
- All 30 pairs completed with no failed attempts. Pair order alternated.
- Poweroff time is measured from the host poweroff request to the guest kernel's power-down marker. It includes each init system's shutdown path and filesystem teardown.

## Results

| Metric | Rynit median (mean, min–max, SD, P95) | Dinit median (mean, min–max, SD, P95) | Paired Rynit − Dinit median (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload-ready marker (ms) | 22.092 (21.425, 14.591–27.515, 3.629, 25.754) | 18.733 (21.843, 17.281–65.333, 11.284, 60.235) | +2.692 (−1.555 to +4.865) |
| Serial login readiness (ms) | 2546.497 (2500.816, 2274.791–2601.658, 103.668, 2597.557) | 2555.057 (2551.534, 2281.668–3591.506, 238.602, 2753.416) | +2.191 (−23.216 to +12.597) |
| Shutdown to kernel poweroff (ms) | 15.013 (16.156, 12.008–40.237, 5.246, 21.397) | 1041.610 (1042.270, 1026.497–1085.708, 10.688, 1055.824) | **−1026.495** (−1029.041 to −1021.184) |
| PID 1 PSS (KiB) | 1560 (1573, 1488–1622, 37.683, 1620) | 2904 (2895, 2791–2914, 23.841, 2914) | −1331 (−1351 to −1290) |

The startup marker and serial login intervals span zero, so this run shows no readiness winner against Dinit. Rynit completed the measured poweroff path about 1.03 seconds faster at the paired median, and all Rynit runs verified orderly shutdown, a read-only root, and zero managed mounts remaining. This is a VM result for one console graph, not a general shutdown guarantee across filesystems or hardware.

## Reproduction and raw evidence

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm \
RYNIT_BENCHMARK_RUNS=$HOME/.cache/rynit-vm/benchmark-runs \
python3 benchmarks/compare.py \
  --image $HOME/.cache/rynit-vm/artix.compare-dinit-r48-diagnostics2.qcow2 \
  --against dinit --pairs 30 --timeout 90 --shutdown --unit-timings
```

- `configuration.json`, `samples.json`, and `summary.json` retain the setup and pair-level data; `raw/` includes all attempt JSON, console serial logs, and isolated diagnostics.
- Image SHA-256: `37e392d7148495dcdf769b8381231a5653cd7e19da05253d5a50f101248adafe`; kernel and initramfs hashes are recorded in `configuration.json`.
- The same Artix guest and native shutdown validation were used for both managers.
