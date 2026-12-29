# Current-source Rynit versus s6, matched Artix console workload

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Rynit was built from the current repository source inside Artix; the core package check passed 145 tests, and all seven split packages were installed. The guest installed Artix `s6 2.15.1.1-1`, `s6-rc 0.8.0.2-2`, `execline 2.10.0.0-1`, and `s6-linux-init 1.2.0.2-2`. This uses the same current-source image chain as the [current-source runit study](../matched-runit-current-source-r1/README.md), where runit is installed but inactive. The same Artix kernel `7.3.8-artix1-1`, initramfs, 4 host-passthrough vCPUs, 4 GiB guest memory, and matched console workload were used for both managers. The host was a Ryzen 5 3600 running CachyOS kernel `7.3.4-1` and QEMU 11.1.3/KVM. Host cache state was uncontrolled.

## Results

Thirty alternating pairs completed with zero failed boots. The workload required mounts, hostname, loopback, three supervised Unix socket workers, and a serial getty.

| Metric | Rynit median | s6 median | Paired Rynit minus s6 (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload ready (ms) | 6.680 | 28.999 | −22.135 [−22.497, −21.735] |
| Serial login ready (ms) | 2,244.524 | 2,261.892 | −20.501 [−30.327, −13.474] |
| PID 1 PSS (KiB) | 1,604 | 562 | +1,040 [+987, +1,042] |
| Aggregate supervisor PSS (KiB) | 1,604 | 4,233.5 | −2,642.5 [−2,674, −2,624] |
| Aggregate supervisor process count | 1 | 18 | −17 [−17, −17] |

Rynit reached both measured markers sooner in this fixture. PID 1 alone used more memory, while the measured supervisor set used less aggregate PSS. These timings are specific to this console service graph and do not establish universal performance or cover desktop readiness, shutdown, or gaming. P99 is omitted because 30 samples are insufficient under the project's quantile policy.

All 30 pairs, configuration, image/kernel/initramfs hashes, fixture deployment serial, per-attempt logs, and summary are retained under `raw/`; SHA-256 checks cover every JSON, serial, and diagnostics file. The linked QCOW2 remains temporary. Package build output and source hashes are retained in the linked [current-source runit report](../matched-runit-current-source-r1/README.md).

Rebuild the s6 fixture on the source-built image and rerun:

```sh
RYNIT_LAB_STATE=vm/state python3 vm/lab.py deploy \
  --refresh-fixtures --compare-guest --compare-s6 --linked \
  --base vm/state/artix-current-runit-v54.qcow2 \
  --output vm/state/artix-current-s6-v54.qcow2

RYNIT_LAB_STATE=vm/state RYNIT_BENCHMARK_RUNS=benchmarks/runs \
python3 benchmarks/compare.py \
  --image vm/state/artix-current-s6-v54.qcow2 \
  --against s6 --pairs 30 --timeout 45
```
