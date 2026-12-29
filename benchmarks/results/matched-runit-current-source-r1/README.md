# Current-source Rynit versus runit, matched Artix console workload

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The current source tree was built inside an Artix guest from the repository PKGBUILDs. All seven split packages were built and installed; the core PKGBUILD test phase passed 145 tests with zero failures. The guest also installed the signed Artix `runit 2.3.1-2` package and retained Dinit. Rynit was `0.1.0-54`. QEMU 11.1.3/KVM used four host-passthrough vCPUs and 4 GiB RAM on a Ryzen 5 3600 with CachyOS host kernel `7.3.4-1`; the guest booted the same Artix kernel `7.3.8-artix1-1` and initramfs for both managers. Host cache state was uncontrolled.

## Results

Thirty alternating pairs completed with no failed boots. The same matched console graph required mounts, hostname, loopback, three supervised Unix socket workers, and a serial getty.

| Metric | Rynit median | runit median | Paired Rynit minus runit (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload ready (ms) | 6.583 | 19.089 | −12.321 [−14.121, −11.242] |
| Serial login ready (ms) | 2,242.275 | 2,254.356 | −7.412 [−18.935, −3.187] |
| PID 1 PSS (KiB) | 1,604 | 652 | +952 [+908, +952] |
| Aggregate supervisor PSS (KiB) | 1,604 | 2,050 | −450.5 [−482, −445] |
| Aggregate supervisor process count | 1 | 7 | −6 [−6, −6] |

For this fixture, Rynit's readiness marker was lower in 29/30 pairs and login readiness in 24/30. PID 1 alone used more memory, while the measured supervisor tree used less aggregate PSS. These results are limited to this Artix console workload and do not establish a universal advantage or measure desktop readiness, shutdown, or gaming performance. P99 is omitted because 30 samples are insufficient under the project's quantile policy.

The raw directory contains all per-attempt JSON and serial/diagnostic logs, the paired summary, configuration and image/kernel/initramfs hashes, plus the package build and fixture setup serial log. SHA-256 checksums cover every retained raw file. All seven guest-built package archives are retained under `packages/`; `input-SHA256SUMS` records the source and benchmark harness files used for the build and run. A separate boot of the exact test image reached Dinit recovery readiness and serial login successfully (QEMU status 0); that result is recorded in `raw/dinit-recovery.json` and `raw/dinit-recovery.serial`. The linked QCOW2 for this historical run was staged under `/tmp`; current reproduction commands keep VM state on Games2.

Rebuild from source and rerun using the project's QEMU harness:

```sh
RYNIT_LAB_STATE=vm/state python3 vm/lab.py deploy \
  --build-in-guest --with-extras all --compare-guest --compare-runit --linked \
  --base vm/state/artix.base.qcow2 \
  --output vm/state/artix-current-runit-v54.qcow2

RYNIT_LAB_STATE=vm/state RYNIT_BENCHMARK_RUNS=benchmarks/runs \
python3 benchmarks/compare.py \
  --image vm/state/artix-current-runit-v54.qcow2 \
  --against runit --pairs 30 --timeout 45
```

An earlier runit attempt on a package-only image was interrupted when its temporary lab state was cleared between turns; it is not included in these statistics. The current-source build and all 30 pairs above were rerun from the preserved Artix base.
