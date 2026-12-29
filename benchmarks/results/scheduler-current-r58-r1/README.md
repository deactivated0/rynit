# Current-release adaptive scheduling study

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

This Artix x86_64 KVM study compared the learned critical-path priority policy
with static priority on Rynit `0.1.0-58`. It ran 30 alternating matched pairs
under each of four conditions: idle, CPU contention, bounded memory pressure,
and storage contention. Each policy completed all 30 boots in every
condition. All 240 evaluation boots exited QEMU successfully, reached the
complete `schedule-lab.target` workload readiness check, shut down without a
forced kill, remounted the root filesystem read-only, and left zero managed
mounts.

Negative paired differences favor adaptive scheduling. Intervals are 95%
bootstrap intervals for the paired median, using 5,000 resamples and seed
`20261214`.

| Condition | Static median | Adaptive median | Paired median difference | 95% interval | Adaptive faster |
|---|---:|---:|---:|---:|---:|
| Idle | 877.5 ms | 796.0 ms | −114.5 ms | −160.5 to −55.5 ms | 21/30 |
| CPU contention | 1,257.0 ms | 1,163.5 ms | −102.0 ms | −224.0 to +42.5 ms | 19/30 |
| Memory pressure | 1,087.5 ms | 955.5 ms | −86.5 ms | −234.0 to +10.5 ms | 19/30 |
| Storage contention | 961.5 ms | 899.5 ms | −41.5 ms | −235.5 to +92.5 ms | 17/30 |

Only the idle condition's interval excludes zero. The other three estimates
favor adaptive at the median, but do not establish a repeatable improvement.
Static remains the default: this is one synthetic service graph on one KVM
host, and the pressure cases remain inconclusive. The study does not establish
a general boot-time win or desktop/gaming benefit.

The chart shows every paired difference and interval:

![Adaptive minus static target readiness for four Artix KVM conditions](paired-readiness.svg)

## Distribution details

Values are guest-reported milliseconds to the workload target becoming ready.
The table retains the mean, standard deviation, range, and nearest-rank P95
for each set of 30 runs. P99 is omitted because 30 samples do not support a
useful tail estimate.

| Condition | Policy | Median | Mean | Standard deviation | Range | P95 |
|---|---|---:|---:|---:|---:|---:|
| Idle | Static | 877.5 | 890.1 | 209.9 | 571–1,783 | 1,081 |
| Idle | Adaptive | 796.0 | 799.1 | 112.3 | 609–1,075 | 971 |
| CPU contention | Static | 1,257.0 | 1,254.2 | 257.8 | 841–1,993 | 1,625 |
| CPU contention | Adaptive | 1,163.5 | 1,170.0 | 192.8 | 672–1,577 | 1,564 |
| Memory pressure | Static | 1,087.5 | 1,076.6 | 185.2 | 659–1,512 | 1,347 |
| Memory pressure | Adaptive | 955.5 | 997.5 | 274.9 | 579–1,526 | 1,515 |
| Storage contention | Static | 961.5 | 1,056.5 | 314.6 | 735–1,894 | 1,882 |
| Storage contention | Adaptive | 899.5 | 964.4 | 217.0 | 642–1,390 | 1,376 |

## Configuration

- Standard Artix packages `rynit`, `rynit-tools`, and `rynit-services`
  `0.1.0-58`; package archives and hashes are in the
  release package report.
- Artix guest kernel `7.3.6-artix1-1`; QEMU 11.1.3 with KVM, host CPU
  passthrough, 4 vCPUs, 4 GiB RAM, and VirtIO storage.
- Host: Ryzen 5 3600, CachyOS kernel `7.3.4-1`.
- The service-start cap was fixed at two jobs. Concurrency remained static in
  both policies, so this comparison isolates learned priority ordering.
- Each pressure mode used three training boots and 14 valid learned startup
  estimates. Evaluation order alternated between static-first and
  adaptive-first; each pair used the same trained image and disposable boot
  snapshots. The CPU, memory, and storage workers were checked by the harness;
  memory runs also required a positive PSI stall delta.
- Host cache state was not controlled. All samples, including outliers, are
  retained.
- This is a serial-console service-readiness workload. It does not measure
  graphical readiness, gaming, frame times, GPU behavior, or physical Radeon
  performance. No GPU test or passthrough was run.

## Reproduction

The prepared fixture image and trained overlays are saved under `vm/state/`;
the image manifest records their hashes and backing relationships. From the
repository root, the study can be rebuilt and repeated with:

```sh
mkdir -p /tmp/rynit-lab-state
export RYNIT_LAB_STATE=/tmp/rynit-lab-state
python3 vm/lab.py deploy --refresh-fixtures --linked \
  --base vm/state/artix-r58-release-flat-compare.qcow2 \
  --output /tmp/rynit-lab-state/artix-r58-scheduler.qcow2
python3 benchmarks/schedule.py \
  --image /tmp/rynit-lab-state/artix-r58-scheduler.qcow2 \
  --pairs 30 --training 3 --pressure idle cpu memory storage \
  --seed 20261214
```

## Preserved evidence

The checksummed `raw/` directory contains both run configurations, all
training and evaluation JSON, full serial logs, merged statistics, image
hashes, Dinit recovery output, and scratch-state deployment output. Verify it
with:

```sh
(cd benchmarks/results/scheduler-current-r58-r1/raw && sha256sum -c SHA256SUMS)
```

The portable Dinit and scratch-deployment JSON files point to the bundled
relative serial-log names; their original host-path JSON is retained beside
each normalized copy.

The original temporary-image hashes were checked against persistent Games2
copies with `qemu-img compare`; each saved image also passed `qemu-img check`.
The Dinit recovery entry on the prepared image reached its recovery marker and
login prompt and exited QEMU with status 0.

The first external-scratch benchmark attempt stopped after successful training
and before evaluation because the harness forced a `/tmp` image path to be
repository-relative. It is retained separately under
`benchmarks/runs/scheduler-20261214T075836Z-496954106/`
and excluded from the results. The path handling was fixed, the benchmark test
suite passed, and a one-pair sanity run succeeded before the full study.
