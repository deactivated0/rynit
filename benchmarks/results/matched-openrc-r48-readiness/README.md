# Matched Rynit/OpenRC readiness run (Artix KVM, Rynit 0.1.0-48)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This current-source 30-pair run uses the corrected readiness fixture, which waits for mounts, hostname, loopback setup, three supervised workers, and an active serial getty before emitting its measurement marker. Earlier matched runs emitted that marker before getty readiness; this run supersedes those measurements for workload and login readiness.

## Method

- 30 alternating Rynit/OpenRC pairs on a single Artix Linux image, with 4 vCPUs and 4096 MiB RAM, sharing the same kernel and initramfs.
- OpenRC was installed in the Artix guest and used native OpenRC scripts and runlevels for the shared console/worker graph.
- QEMU snapshots were used; host cache eviction was not controlled. Host: Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`; QEMU 11.1.3. Guest kernel: Artix `7.3.8-artix1-1`.
- All 30 pairs completed with no failed attempts; pair order alternated.

## Results

| Metric | Rynit median (mean, min–max, SD, P95) | OpenRC median (mean, min–max, SD, P95) | Paired Rynit − OpenRC median (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload-ready marker (ms) | 15.339 (17.305, 14.486–23.394, 3.241, 23.136) | 134.368 (135.912, 121.376–157.759, 8.325, 156.277) | **−117.466** (−120.549 to −113.278) |
| Serial login readiness (ms) | 2271.748 (2279.270, 2247.168–2350.636, 22.736, 2317.839) | 2351.808 (2356.152, 2323.622–2437.010, 29.851, 2436.961) | **−76.234** (−91.025 to −52.258) |
| PID 1 PSS (KiB) | 1557 (1575, 1481–1620, 38.762, 1620) | 293 (293, 288–298, 3.303, 297) | +1265 (+1262 to +1316) |
| Aggregate supervisor PSS (KiB) | 1557 (1575, 1481–1620, 38.762, 1620) | 2364 (2365, 2352–2380, 7.044, 2377) | −800 (−810 to −757) |
| Supervisor process count | 1 | 7 | −6 |

Rynit was faster on the workload-ready marker and serial login in all 30 pairs. It used 800 KiB less aggregate supervisor PSS at the paired median, although Rynit PID 1 alone used about 1.24 MiB more PSS than OpenRC PID 1. This Artix VM comparison does not establish full desktop, native hardware, contention, or gaming performance.

## Reproduction and raw evidence

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm \
RYNIT_BENCHMARK_RUNS=$HOME/.cache/rynit-vm/benchmark-runs \
python3 benchmarks/compare.py \
  --image $HOME/.cache/rynit-vm/artix.compare-openrc-r48-readiness.qcow2 \
  --against openrc --pairs 30 --timeout 120 --unit-timings
```

- `configuration.json`, `samples.json`, and `summary.json` preserve the setup, individual pairs, and statistics; `raw/` contains attempt JSON and serial logs.
- The image SHA-256 is `d35a15ec20b7d879d2a65c3180a34c5576b5a968e718da236a053707f82592d7`; image chain and kernel/initramfs hashes are recorded in `configuration.json`.
- Fixture tests cover OpenRC service generation; the 30-pair run validates the generated OpenRC runtime graph in Artix KVM.
