# Rynit v54 versus OpenRC, matched Artix console workload

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Thirty alternating pairs completed on the same Artix package image, kernel, initramfs, QEMU configuration, and console workload. Rynit was `0.1.0-54`; the guest installed signed Artix `openrc 0.64.4-1`. The VM used four host-passthrough vCPUs and 4 GiB RAM on a Ryzen 5 3600 with CachyOS kernel `7.3.4-1`, under QEMU 11.1.3/KVM. Host cache state was uncontrolled.

## Results

| Metric | Rynit median | OpenRC median | Paired Rynit minus OpenRC (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload ready (ms) | 490.959 | 931.615 | −457.070 [−524.682, −428.516] |
| Serial login ready (ms) | 6,541.037 | 7,066.797 | −366.468 [−744.038, −129.404] |
| PID 1 PSS (KiB) | 1,607 | 293 | +1,313.5 [+1,306, +1,315] |
| Aggregate supervisor PSS (KiB) | 1,607 | 2,366.5 | −763 [−771, −757] |

Rynit reached the workload marker sooner in all 30 pairs. Login readiness was also sooner at the paired median, with a 95% interval below zero. Rynit used more memory in PID 1 alone, but less across the measured supervisor processes. These measurements apply to this console service graph; they do not establish a universal advantage or cover graphical desktop readiness, shutdown, or gaming performance. P99 is omitted because 30 samples are insufficient under the project's quantile policy.

All 30 pairs completed with zero failed boots. Raw serial logs, diagnostics, per-attempt JSON, paired samples, configuration and summary are retained in `raw/`; SHA-256 checks cover each JSON, serial, and diagnostics file. The exact image chain, kernel and initramfs hashes are recorded in `raw/configuration.json`. The linked QCOW2 overlay remains in temporary lab storage and is not part of this evidence archive.

Rebuild the fixture and repeat from the same packaged base with:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-state python3 vm/lab.py deploy \
  --refresh-fixtures --compare-guest --compare-openrc --linked \
  --base /tmp/rynit-lab-state/artix-current-all-v54-r1.qcow2 \
  --output /tmp/rynit-lab-state/artix-v54-openrc-compare-r1.qcow2

RYNIT_LAB_STATE=/tmp/rynit-lab-state \
RYNIT_BENCHMARK_RUNS=/tmp/rynit-bench-current-v54 \
python3 benchmarks/compare.py \
  --image /tmp/rynit-lab-state/artix-v54-openrc-compare-r1.qcow2 \
  --against openrc --pairs 30 --timeout 45
```
