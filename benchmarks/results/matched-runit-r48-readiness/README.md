# Matched Rynit/runit readiness run (Artix KVM, Rynit 0.1.0-48)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This current-source 30-pair run uses the corrected readiness fixture, which waits for mounts, hostname, loopback setup, three supervised workers, and an active serial getty. Earlier matched data emitted its marker before getty readiness and is not comparable under this criterion.

## Method

- 30 alternating Rynit/runit pairs on a single Artix Linux image, 4 vCPUs and 4096 MiB RAM, using the same kernel and initramfs.
- runit was installed in Artix and used its native runit-init/runsvdir service graph.
- QEMU snapshots were used; host cache eviction was not controlled. Host: Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`; QEMU 11.1.3. Guest kernel: Artix `7.3.8-artix1-1`.
- All 30 pairs completed with no failed attempts; pair order alternated.

## Results

| Metric | Rynit median (mean, min–max, SD, P95) | runit median (mean, min–max, SD, P95) | Paired Rynit − runit median (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload-ready marker (ms) | 15.655 (16.996, 14.453–24.487, 2.850, 23.675) | 28.430 (29.090, 20.774–62.448, 7.175, 34.867) | **−11.639** (−13.717 to −9.078) |
| Serial login readiness (ms) | 2277.926 (2280.742, 2249.422–2316.274, 18.971, 2313.427) | 2281.837 (2284.521, 2252.741–2334.283, 19.730, 2321.400) | −3.079 (−19.957 to +12.462) |
| PID 1 PSS (KiB) | 1556 (1566, 1488–1620, 34.341, 1616) | 652 (651, 648–656, 2.675, 656) | +904 (+900 to +912) |
| Aggregate supervisor PSS (KiB) | 1556 (1566, 1488–1620, 34.341, 1616) | 2050 (2048, 2031–2066, 7.871, 2061) | −490 (−498 to −482) |
| Supervisor process count | 1 | 7 | −6 |

Rynit reached the workload-ready marker sooner in 29 of 30 pairs. The login-readiness interval spans zero, so this run does not establish a login winner. Rynit PID 1 PSS alone was 904 KiB higher, while aggregate supervisor PSS was 490 KiB lower at the paired median. The comparison is limited to this small console workload and the stated VM setup.

## Reproduction and raw evidence

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm \
RYNIT_BENCHMARK_RUNS=$HOME/.cache/rynit-vm/benchmark-runs \
python3 benchmarks/compare.py \
  --image $HOME/.cache/rynit-vm/artix.compare-runit-r48-readiness.qcow2 \
  --against runit --pairs 30 --timeout 90 --unit-timings
```

- `configuration.json`, `samples.json`, and `summary.json` store configuration, every pair, and statistics. `raw/` contains each attempt JSON report and serial trace.
- The image SHA-256 is `42de513384d0e265d2a83308e254ed8e29de8a8f22ec1871f99d79e3b0f36a1`; image chain and kernel/initramfs hashes are in `configuration.json`.
- Fixture tests cover runit readiness generation; all 30 pairs validated the guest service graph.
