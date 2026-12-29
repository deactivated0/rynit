# Current-source Rynit versus Dinit, matched Artix console workload

Rynit was built from the current repository source inside Artix; the core package check passed 145 tests, and all seven split packages were installed. Dinit was `0.23.0-1`. This comparison uses the same current-source image chain as the [current-source runit study](../matched-runit-current-source-r1/README.md), where runit is installed but inactive. The same Artix kernel `7.3.8-artix1-1`, initramfs, 4 host-passthrough vCPUs, 4 GiB guest memory, and console workload were used for both managers. The host was a Ryzen 5 3600 running CachyOS kernel `7.3.4-1` and QEMU 11.1.3/KVM. Host cache state was uncontrolled.

For plain-language definitions of medians and uncertainty ranges, see the [benchmark reading guide](../../reading-guide.md).

## Results

Thirty alternating pairs completed with zero failed boots. The workload required mounts, hostname, loopback, three supervised Unix socket workers, and a serial getty.

Times are in milliseconds; smaller means faster. The last column is Rynit minus Dinit, so a negative value favors Rynit. The interval is a 95% uncertainty range; if it crosses zero, this run does not clearly show which system was faster for that checkpoint.

| Metric | Rynit median | Dinit median | Paired Rynit minus Dinit (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload ready (ms) | 6.844 | 7.155 | −0.282 [−0.498, −0.107] |
| Serial login ready (ms) | 2,219.769 | 2,218.299 | +2.835 [−1.512, +9.410] |
| PID 1 PSS (KiB) | 1,603 | 2,890 | −1,293.5 [−1,326, −1,282] |

The manager marker favored Rynit by a small interval in this fixture; login readiness has no established winner. This result is separate from the v54 package-image comparison because the guest base and image chain differ. The measured difference must not be generalized to other service graphs or desktop/gaming workloads. Shutdown and graphics were not measured. P99 is omitted because 30 samples are insufficient under the project's quantile policy.

All 30 pairs, configuration, image/kernel/initramfs hashes, fixture deployment serial, per-attempt logs, and summary are retained under `raw/`; SHA-256 checks cover every JSON, serial, and diagnostics file. The linked QCOW2 remains temporary. Package build output and source hashes are retained in the linked [current-source runit report](../matched-runit-current-source-r1/README.md).

Reproduce using the staged image from the current-source runit report, refresh the default Dinit fixture, and then run:

```sh
RYNIT_LAB_STATE=vm/state python3 vm/lab.py deploy \
  --refresh-fixtures --compare-guest --linked \
  --base vm/state/artix-current-runit-v54.qcow2 \
  --output vm/state/artix-current-dinit-v54.qcow2

RYNIT_LAB_STATE=vm/state RYNIT_BENCHMARK_RUNS=benchmarks/runs \
python3 benchmarks/compare.py \
  --image vm/state/artix-current-dinit-v54.qcow2 \
  --against dinit --pairs 30 --timeout 45
```
