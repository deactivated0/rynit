# Rynit v54 versus s6, matched Artix console workload

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Thirty alternating pairs completed on the same Artix package image, kernel, initramfs, QEMU configuration, and console workload. Rynit was `0.1.0-54`; the guest installed Artix `s6 2.15.1.1-1`, `s6-rc 0.8.0.2-2`, `execline 2.10.0.0-1`, and `s6-linux-init 1.2.0.2-2`. The VM used four host-passthrough vCPUs and 4 GiB RAM on a Ryzen 5 3600 with CachyOS kernel `7.3.4-1`, under QEMU 11.1.3/KVM. Host cache state was uncontrolled.

## Results

| Metric | Rynit median | s6 median | Paired Rynit minus s6 (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload ready (ms) | 698.966 | 698.454 | +4.341 [−20.161, +41.170] |
| Serial login ready (ms) | 6,929.381 | 6,638.069 | +124.961 [−129.711, +594.190] |
| PID 1 PSS (KiB) | 1,604 | 562 | +1,040.5 [+992, +1,043] |
| Aggregate supervisor PSS (KiB) | 1,604 | 4,229.5 | −2,629 [−2,663, −2,623] |
| Aggregate supervisor process count | 1 | 18 | −17 [−17, −17] |

Neither readiness interval establishes a winner. Rynit's PID 1 alone used more memory in this fixture, while the full measured supervisor set used less aggregate PSS. This is one matched console workload; it does not measure desktop readiness, shutdown, or gaming performance. P99 is omitted because 30 samples are insufficient under the project's quantile policy.

All 30 pairs completed with zero failed boots. Raw serial logs, diagnostics, per-attempt JSON, paired samples, configuration and summary are retained in `raw/`; SHA-256 checks cover each JSON, serial, and diagnostics file. The exact VM image chain, kernel and initramfs hashes are in `raw/configuration.json`. The linked QCOW2 overlay remains in temporary lab storage and is not part of this evidence archive.

An earlier setup attempt omitted `--compare-s6`, so its image did not contain the s6 runner. All 30 s6 attempts failed before readiness and that run produced no valid pairs; it is retained under `setup-diagnostics/` and excluded from the results above. The corrected overlay installed and verified the signed Artix s6 packages before timing.

Reproduce with the staged image (or rebuild it from the recorded package base using `vm/lab.py deploy --refresh-fixtures --compare-guest --compare-s6 --linked`):

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-state \
python3 benchmarks/compare.py \
  --image /tmp/rynit-lab-state/artix-v54-s6-compare-r1.qcow2 \
  --against s6 --pairs 30 --timeout 45
```
