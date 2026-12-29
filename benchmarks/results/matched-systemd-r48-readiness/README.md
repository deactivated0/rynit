# Matched Rynit/systemd readiness run (Arch KVM, Rynit 0.1.0-48)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This current-source 30-pair run uses the corrected readiness gate and a dedicated virtual serial port for machine-readable timing records. The gate requires mounts, hostname, loopback setup, all three supervised workers, and an active serial getty. This run supersedes the earlier systemd comparison for readiness figures; the earlier console marker could interleave with getty output.

## Method and limits

- 30 alternating Rynit/systemd pairs, each with 4 vCPUs and 4096 MiB RAM, on the same Arch root filesystem, kernel, and initramfs. The same Artix kernel and initramfs are used; the systemd root filesystem is Arch because systemd is not an Artix-supported init choice.
- QEMU snapshots were used; host cache eviction was not controlled. Host: Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`; QEMU 11.1.3. Guest kernel: `7.3.8-artix1-1`.
- All 30 pairs completed, with no failed attempts. Pair order alternated.
- The root filesystem is Arch, so this does not measure Rynit on its intended Artix install. It is a matched init comparison in one Arch userspace.

## Results

| Metric | Rynit median (mean, min–max, SD, P95) | systemd median (mean, min–max, SD, P95) | Paired Rynit − systemd median (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload-ready marker (ms) | 21.311 (24.389, 14.571–123.669, 19.058, 29.472) | 244.257 (246.220, 233.100–272.427, 10.521, 271.545) | **−222.834** (−226.094 to −220.886) |
| Serial login readiness (ms) | 2283.500 (2329.028, 2249.775–2801.136, 139.908, 2731.005) | 2504.897 (2525.032, 2462.284–3052.847, 104.363, 2590.048) | **−216.767** (−235.320 to −196.914) |
| PID 1 PSS (KiB) | 1603 (1614, 1599–1669, 24.318, 1667) | 13856 (13853, 13747–13927, 43.627, 13909) | −12242 (−12258 to −12218) |
| PID 1 read calls | 2336 (2337, 2335–2339, 0.959, 2339) | 3663 (3662, 3655–3669, 3.300, 3667) | −1325.5 (−1327 to −1324) |

Rynit's workload-ready marker was lower in all pairs; serial login readiness was lower in 27 of 30. Rynit PID 1 PSS was lower by 12,242 KiB at the paired median. These results apply to this service graph and Arch userspace; they do not establish a full desktop or physical-hardware performance result.

## Reproduction and raw evidence

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm \
RYNIT_BENCHMARK_RUNS=$HOME/.cache/rynit-vm/benchmark-runs \
python3 benchmarks/compare.py \
  --image $HOME/.cache/rynit-vm/artix.compare-systemd-r48-diagnostics.qcow2 \
  --against systemd --pairs 30 --timeout 120 --unit-timings
```

- `configuration.json`, `samples.json`, and `summary.json` preserve the environment, individual pairs, and full summaries. `raw/` contains serial logs, isolated diagnostic serial captures, and per-attempt JSON.
- The QCOW2 image SHA-256 is `13f22c917436d7ff7fd43db5723d22fee7bebb48259c6f42c96ae2a63278c135`; kernel and initramfs hashes are in `configuration.json`.
- Fixture generation tests cover the systemd target and service dependencies. The 30-pair KVM run validates the generated systemd graph.
