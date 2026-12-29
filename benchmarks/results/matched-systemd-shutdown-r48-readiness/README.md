# Matched Rynit/systemd boot and shutdown run (Arch KVM, Rynit 0.1.0-48)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This current-source 30-pair run uses the corrected readiness gate and isolated diagnostic serial output. It waits for mounts, hostname, loopback, three supervised workers, and active serial getty, then requests native poweroff. Both managers run on the same Arch root filesystem with the same Artix kernel and initramfs.

## Method and limits

- 30 alternating Rynit/systemd pairs, 4 vCPUs and 4096 MiB RAM, same root filesystem, kernel and initramfs.
- The root filesystem is Arch, since systemd is not an Artix-supported init choice. This does not measure Rynit on an Artix install.
- QEMU snapshots were used; host cache eviction was not controlled. Host: Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`; QEMU 11.1.3. Guest kernel: `7.3.8-artix1-1`.
- All 30 pairs completed without failed attempts. Poweroff timing runs from the host request to guest kernel power-down.

## Results

| Metric | Rynit median (mean, min–max, SD, P95) | systemd median (mean, min–max, SD, P95) | Paired Rynit − systemd median (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload-ready marker (ms) | 21.121 (21.632, 15.084–28.203, 2.795, 27.386) | 243.542 (244.472, 231.968–296.475, 12.009, 255.534) | −219.399 (−227.836 to −216.374) |
| Serial login readiness (ms) | 2284.368 (2287.200, 2259.494–2319.742, 14.731, 2314.855) | 2497.316 (2502.367, 2472.406–2567.843, 22.307, 2558.875) | −214.879 (−225.806 to −204.280) |
| Shutdown to kernel poweroff (ms) | 14.982 (15.146, 11.805–20.470, 2.488, 19.541) | 77.343 (78.013, 66.682–95.009, 6.866, 90.629) | −61.655 (−66.163 to −57.509) |
| PID 1 PSS (KiB) | 1604 (1616, 1535–1671, 31.849, 1671) | 13858 (13851, 13741–13911, 37.462, 13898) | −12250 (−12260 to −12209) |

Rynit was faster at the workload-ready marker, serial login, and poweroff in all 30 pairs. Its PID 1 PSS was 12,250 KiB lower at the paired median. These results are specific to this graph and shared Arch userspace, not an Artix installation or full desktop comparison.

## Reproduction and raw evidence

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm \
RYNIT_BENCHMARK_RUNS=$HOME/.cache/rynit-vm/benchmark-runs \
python3 benchmarks/compare.py \
  --image $HOME/.cache/rynit-vm/artix.compare-systemd-r48-diagnostics2.qcow2 \
  --against systemd --pairs 30 --timeout 120 --shutdown --unit-timings
```

- `configuration.json`, `samples.json`, and `summary.json` preserve the setup and all pairs. `raw/` contains each serial trace, diagnostic channel capture, and per-attempt JSON.
- Image SHA-256: `2509bcff515f9357d1cb5fd9052d6c63aa51a9c9333a5e16f5bc01f4497a300c`; kernel/initramfs hashes are in `configuration.json`.
- Fixture tests validate systemd graph generation. All 30 native systemd shutdown comparisons completed successfully.
