# Matched Rynit/runit boot and shutdown run (Artix KVM, Rynit 0.1.0-48)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This current-source 30-pair comparison uses the corrected readiness gate and a dedicated diagnostic serial channel. The gate waits for mounts, hostname, loopback setup, three supervised workers, and the serial getty. It then requests native poweroff. Rynit shutdown is checked for orderly completion, a read-only root, and zero remaining managed mounts.

## Method

- 30 alternating Rynit/runit pairs on one Artix guest with 4 vCPUs, 4096 MiB RAM, and the same kernel/initramfs.
- runit uses Artix runit-init and runsvdir.
- QEMU snapshots were used; host cache eviction was not controlled. Host: Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`; QEMU 11.1.3. Guest kernel: Artix `7.3.8-artix1-1`.
- All 30 pairs completed without failed attempts. Shutdown time runs from host poweroff request to guest kernel power-down.

## Results

| Metric | Rynit median (mean, min–max, SD, P95) | runit median (mean, min–max, SD, P95) | Paired Rynit − runit median (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload-ready marker (ms) | 15.209 (17.277, 14.450–24.757, 3.502, 23.949) | 24.451 (24.549, 19.972–30.958, 2.758, 29.817) | −8.703 (−9.761 to −5.851) |
| Serial login readiness (ms) | 2277.015 (2278.539, 2252.428–2319.490, 15.382, 2317.514) | 2280.351 (2279.649, 2255.080–2300.932, 10.831, 2299.170) | −2.710 (−12.246 to +3.732) |
| Shutdown to kernel poweroff (ms) | 15.030 (15.445, 12.389–20.890, 2.289, 20.288) | 1870.906 (1870.876, 1863.298–1880.901, 3.784, 1876.374) | −1856.087 (−1857.286 to −1854.621) |
| PID 1 PSS (KiB) | 1552 (1559, 1488–1616, 34.171, 1616) | 652 (651, 648–656, 2.657, 656) | +900 (+900 to +912) |
| Aggregate supervisor PSS (KiB) | 1552 (1559, 1488–1616, 34.171, 1616) | 2413 (2421, 2382–2516, 24.852, 2455) | −860 (−869 to −852) |

Rynit's workload-ready marker and measured poweroff were faster for this service graph. The serial login interval spans zero, so it does not establish a login-readiness winner. Rynit PID 1 alone used 900 KiB more PSS; the complete runit supervisor tree used 860 KiB more aggregate PSS at the paired median. All Rynit poweroffs were orderly with root read-only and zero managed mounts remaining. This is a single VM workload, not a universal shutdown guarantee.

## Reproduction and raw evidence

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm \
RYNIT_BENCHMARK_RUNS=$HOME/.cache/rynit-vm/benchmark-runs \
python3 benchmarks/compare.py \
  --image $HOME/.cache/rynit-vm/artix.compare-runit-r48-diagnostics3.qcow2 \
  --against runit --pairs 30 --timeout 120 --shutdown --unit-timings
```

- `configuration.json`, `samples.json`, and `summary.json` keep every sample and the statistics; `raw/` contains attempt JSON, console traces, and diagnostic records.
- Image SHA-256: `d796096b3ef7b67c6d2edfc6359654c9d72b83adc8b2685efe302b6cdfe6b30d`; image chain and kernel/initramfs hashes are in `configuration.json`.
- Fixture tests verify the runit readiness marker lifecycle. The 30-pair run verifies the generated runit service graph in Artix KVM.
