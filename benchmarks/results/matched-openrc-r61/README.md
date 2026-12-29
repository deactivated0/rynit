# Current-source Rynit 0.1.0-61 versus OpenRC

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Thirty alternating paired boots completed on the same Artix x86_64 image and boot files, with zero failed attempts. Rynit was the production `0.1.0-61` package built without `vm-reexec-test`. OpenRC was Artix `0.64.4-1` with `libeinfo 0.64.4-1`; the downloaded OpenRC package had a valid Artix Buildbot signature. Both sides ran the same console workload for mounts, hostname, loopback, three supervised Unix-socket workers and a serial getty.

The host was a Ryzen 5 3600 on CachyOS kernel `7.3.4-1-cachyos`, with QEMU 11.1.3/KVM, 4 guest vCPUs, 4096 MiB, and `cache=none`. The base image, Artix kernel and initramfs hashes match the r61 s6 run. Host caches were uncontrolled. The per-attempt manager-ready times varied widely in this run; all samples and outliers are retained and the paired result is specific to this test session and image.

## Results

| Metric | Rynit median (mean; min–max; SD; P95) | OpenRC median (mean; min–max; SD; P95) |
|---|---:|---:|
| Manager to workload ready (ms) | 753.432 (787.052; 168.455–1,492.168; 353.878; 1,393.788) | 1,601.481 (1,590.856; 513.288–2,927.703; 605.688; 2,651.443) |
| Serial login ready (ms) | 5,131.065 (5,248.502; 3,544.749–6,576.942; 749.425; 6,423.209) | 6,172.398 (6,210.925; 4,191.003–7,995.312; 838.261; 7,698.463) |
| PID 1 PSS (KiB) | 1,824 (1,831.633; 1,760–1,892; 51.073; 1,892) | 293.5 (295.467; 287–313; 6.647; 312) |
| Aggregate supervisor PSS (KiB) | 1,824 (1,831.633; 1,760–1,892; 51.073; 1,892) | 2,366 (2,388.2; 2,350–2,629; 59.223; 2,483) |
| Aggregate supervisor processes | 1 | 7 |

| Paired measure (Rynit minus OpenRC) | Median difference | 95% median-rank interval | Pairs favoring Rynit |
|---|---:|---:|---:|
| Manager to workload ready | −727.291 ms | [−1,002.961, −327.566] ms | 27/30 |
| Serial login ready | −896.453 ms | [−1,594.333, −401.113] ms | 25/30 |
| PID 1 PSS | +1,532 KiB | [+1,519, +1,588] KiB | 0/30 |
| Aggregate supervisor PSS | −545 KiB | [−593, −537] KiB | 30/30 |

For this run, both paired timing intervals favor Rynit, while Rynit PID 1 used more memory than OpenRC's PID 1 and the complete Rynit supervisor set used less PSS than OpenRC's seven processes. The timing spread is large, so the median and interval should be read with the retained distributions and the uncontrolled host cache limitation. The s6 report is a separate run; its timings must not be combined with this sample. P99 is omitted because 30 observations are below the project's P99 threshold. No shutdown, graphical desktop, game, or GPU test was run.

After deployment, the comparison image's Dinit recovery path reached serial login and QEMU exited with status 0. Its trace is `dinit-recovery.serial`, with summary `dinit-recovery.json`.

## Reproduction

The historical comparison image and Artix base were staged in `/tmp/rynit-compare-r61`; only compact data and plots are retained because Games2 had about 531 MiB free. Those VM images are not retained. The commands below store a new comparison under Games2; if the r61 base has been cleared, rebuild it using the Dinit report first. A rebuilt image is a new experiment and must not be merged with these samples.

```sh
mkdir -p vm/state/rynit-r61
RYNIT_LAB_STATE=vm/state/rynit-r61 PYTHONPATH=vm python vm/lab.py --timeout 180 deploy \
  --refresh-fixtures --compare-guest --compare-openrc --linked \
  --base vm/state/rynit-r61/artix.r61.base.qcow2 \
  --output vm/state/rynit-r61/artix.r61.openrc.qcow2

RYNIT_LAB_STATE=vm/state/rynit-r61 \
RYNIT_BENCHMARK_RUNS=benchmarks/runs/matched-openrc-r61 PYTHONPATH=vm \
python benchmarks/compare.py \
  --image vm/state/rynit-r61/artix.r61.openrc.qcow2 \
  --against openrc --pairs 30 --timeout 45
```

If the temporary base is gone, rebuilding it creates a new experiment. Do not merge such samples with these results or call them an exact reproduction. The raw attempt JSON and serial traces, configuration, paired plot, and deploy/recovery output are retained here. `SOURCE_SHA256SUMS` lists the comparison and VM harness source; the production Rynit source is documented by the r61 package source manifest. `SHA256SUMS` covers the report evidence. The exact boot file and disk-chain hashes are in `raw/configuration.json`.
