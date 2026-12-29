# Current-source Rynit versus systemd boot and shutdown

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This is a separate shutdown-enabled 30-pair run using the exact same prepared Arch root, current-source Rynit packages, Artix kernel/initramfs, and console workload as the [systemd boot comparison](../matched-systemd-current-source-r1/README.md). Systemd runs from Arch `262.2-1`; Rynit is `0.1.0-54` built inside Artix. The unavoidable Arch-versus-Artix userspace difference is described in the boot report.

## Results

All 30 pairs completed with zero failed boots. Every Rynit shutdown reported `shutdown_forced=false`, root read-only, and zero managed mounts; all systemd shutdowns passed the read-only-root marker check.

| Metric | Rynit median | systemd median | Paired Rynit minus systemd (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload ready (ms) | 6.202 | 170.305 | −164.017 [−168.296, −161.845] |
| Serial login ready (ms) | 2,208.378 | 2,359.279 | −152.735 [−158.353, −146.427] |
| Poweroff request to kernel poweroff (ms) | 12.944 | 72.432 | −58.892 [−61.871, −55.188] |
| PID 1 PSS (KiB) | 1,603 | 13,869 | −12,252 [−12,272, −12,214] |

These are console VM results for this service graph, not desktop, gaming, physical-GPU, or universal performance claims. Host cache state was uncontrolled. P99 is omitted because 30 samples are insufficient under the project's quantile policy.

All paired attempts, poweroff traces, JSON summaries, setup serial, hashes and the systemd preparation input manifest are retained in `raw/`. The Arch and Artix boot disks remain temporary; reproduce them with the commands in the [boot report](../matched-systemd-current-source-r1/README.md), then add `--shutdown` to the benchmark invocation:

```sh
RYNIT_LAB_STATE=vm/state RYNIT_BENCHMARK_RUNS=benchmarks/runs \
python3 benchmarks/compare.py \
  --image vm/state/arch-current-systemd-v54.qcow2 \
  --against systemd --pairs 30 --timeout 60 --shutdown
```
