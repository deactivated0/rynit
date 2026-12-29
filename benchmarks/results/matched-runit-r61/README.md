# Current-source Rynit 0.1.0-61 versus runit

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Thirty alternating paired boots completed on the same Artix x86_64 image and boot files, with zero failed attempts. Rynit was the production `0.1.0-61` package built without `vm-reexec-test`; runit was Artix `2.3.1-2` with a valid Artix Buildbot package signature. The matched console workload waits for mounts, hostname, loopback, three supervised Unix-socket workers and the serial getty.

The host was a Ryzen 5 3600 on CachyOS kernel `7.3.4-1-cachyos`, with QEMU 11.1.3/KVM, 4 guest vCPUs, 4096 MiB and `cache=none`. The base, kernel and initramfs hashes match the r61 s6 and OpenRC comparisons. Host caches were uncontrolled. Both manager-ready and login samples have broad distributions; paired intervals that include zero are inconclusive.

## Results

| Metric | Rynit median (mean; min–max; SD; P95) | runit median (mean; min–max; SD; P95) |
|---|---:|---:|
| Manager to workload ready (ms) | 246.210 (348.410; 22.987–1,251.137; 290.625; 826.898) | 271.288 (364.873; 32.644–1,127.326; 270.279; 774.578) |
| Serial login ready (ms) | 4,025.722 (3,866.869; 2,538.574–5,993.540; 914.967; 5,322.901) | 3,921.688 (3,828.211; 2,583.798–5,807.208; 879.766; 5,092.658) |
| PID 1 PSS (KiB) | 1,826.5 (1,827.233; 1,756–1,893; 56.754; 1,892) | 652 (651.467; 648–656; 2.515; 656) |
| Aggregate supervisor PSS (KiB) | 1,826.5 (1,827.233; 1,756–1,893; 56.754; 1,892) | 2,053.5 (2,051.467; 2,038–2,062; 5.776; 2,058) |
| Aggregate supervisor processes | 1 | 7 |

| Paired measure (Rynit minus runit) | Median difference | 95% median-rank interval | Pairs favoring Rynit |
|---|---:|---:|---:|
| Manager to workload ready | −10.411 ms | [−57.246, +72.786] ms | 16/30 |
| Serial login ready | −37.473 ms | [−116.795, +86.071] ms | 18/30 |
| PID 1 PSS | +1,176 KiB | [+1,115, +1,236] KiB | 0/30 |
| Aggregate supervisor PSS | −226 KiB | [−286, −170] KiB | 30/30 |

Neither timing interval establishes a readiness winner for this fixture. Rynit's PID 1 PSS was higher in every pair; total supervisor PSS was lower in every pair because runit used seven supervisor processes. P99 is omitted because 30 observations are below the project's P99 threshold. This is a console comparison without shutdown, desktop, or gaming measurement.

Dinit recovery was tested on the runit comparison image: it reached console login at 6,777 ms and QEMU exited with status 0. See `dinit-recovery.serial` and `dinit-recovery.json`.

## Reproduction

The historical comparison overlay and Artix base were staged in `/tmp/rynit-compare-r61`; only compact samples and plots are retained because Games2 had about 531 MiB free. Those VM images are not retained. The commands below store a new comparison under Games2; if the r61 base has been cleared, rebuild it using the Dinit report first. A rebuilt image is a new experiment and must not be merged with these samples.

```sh
mkdir -p vm/state/rynit-r61
RYNIT_LAB_STATE=vm/state/rynit-r61 PYTHONPATH=vm python vm/lab.py --timeout 180 deploy \
  --refresh-fixtures --compare-guest --compare-runit --linked \
  --base vm/state/rynit-r61/artix.r61.base.qcow2 \
  --output vm/state/rynit-r61/artix.r61.runit.qcow2

RYNIT_LAB_STATE=vm/state/rynit-r61 \
RYNIT_BENCHMARK_RUNS=benchmarks/runs/matched-runit-r61 PYTHONPATH=vm \
python benchmarks/compare.py \
  --image vm/state/rynit-r61/artix.r61.runit.qcow2 \
  --against runit --pairs 30 --timeout 45
```

Rebuilt images after the temporary base is removed are new experiments, not exact reproductions. Raw attempts, configuration, deployment and Dinit recovery traces, paired plot and checksums are retained here. `SOURCE_SHA256SUMS` identifies the comparison and VM harness source; the production Rynit source is recorded in the r61 package source manifest. `SHA256SUMS` covers report evidence. See `raw/configuration.json` for exact disk-chain, kernel and initramfs hashes.
