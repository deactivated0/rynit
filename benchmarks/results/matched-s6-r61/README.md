# Current-source Rynit 0.1.0-61 versus s6

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Thirty alternating QEMU/KVM pairs completed on one Artix x86_64 image with zero failed boots. Rynit was the production `0.1.0-61` package built without the VM-only re-exec feature. The s6 side used Artix `s6 2.15.1.1-1`, `s6-rc 0.8.0.2-2`, `execline 2.10.0.0-1`, `skalibs 2.16.0.0-1`, and signed `s6-linux-init 1.2.0.2-2`. The matched workload waits for mounts, hostname, loopback, three supervised Unix-socket workers and the serial getty.

The host was a Ryzen 5 3600 on CachyOS kernel `7.3.4-1-cachyos`, using QEMU 11.1.3/KVM, 4 vCPUs, 4096 MiB guest memory and `cache=none`. Both variants share Artix kernel/initramfs hashes and the same QCOW2 backing chain. Host caches were uncontrolled. The raw configuration and disk-chain hashes are in `raw/configuration.json`.

## Results

| Metric | Rynit median | s6 median | Paired Rynit minus s6 (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload ready | 22.560 ms | 48.719 ms | −27.338 ms [−31.620, −20.767] |
| Serial login ready | 2,620.668 ms | 2,693.200 ms | −39.035 ms [−111.514, +19.146] |
| PID 1 PSS | 1,824 KiB | 562 KiB | +1,259 KiB [+1,200, +1,263] |
| Aggregate supervisor PSS | 1,824 KiB | 4,228 KiB | −2,410 KiB [−2,462, −2,403] |
| Aggregate supervisor processes | 1 | 18 | −17 [−17, −17] |

The manager-to-workload interval favors Rynit for this console fixture; 28 of 30 pairs were lower, and the 95% interval is below zero. Login readiness is inconclusive because its interval includes zero. Rynit PID 1 used more PSS in every pair, while the aggregate supervisor set used less PSS because s6 ran 18 processes. One Rynit manager-ready sample was 483.643 ms and remains in the raw data. P99 is omitted because 30 samples are insufficient under the project policy. This does not establish a universal boot winner, a desktop result, or a shutdown comparison.

After the comparison fixture was deployed, the image's separate Dinit recovery boot reached its console login at 19,490 ms and exited QEMU with status 0. Its trace is retained as `dinit-recovery.serial` and `dinit-recovery.json`.

## Reproduction

The historical comparison image and Artix base were staged in `/tmp/rynit-compare-r61`; only compact traces and plots are retained because Games2 had about 531 MiB free. Those VM images are not retained. The commands below store a new comparison under Games2; if the r61 base has been cleared, rebuild it using the Dinit report first. A rebuilt image is a new experiment and must not be merged with these samples.

```sh
mkdir -p vm/state/rynit-r61
RYNIT_LAB_STATE=vm/state/rynit-r61 PYTHONPATH=vm python vm/lab.py --timeout 180 deploy \
  --refresh-fixtures --compare-guest --compare-s6 --linked \
  --base vm/state/rynit-r61/artix.r61.base.qcow2 \
  --output vm/state/rynit-r61/artix.r61.s6.qcow2

RYNIT_LAB_STATE=vm/state/rynit-r61 \
RYNIT_BENCHMARK_RUNS=benchmarks/runs/matched-s6-r61 PYTHONPATH=vm \
python benchmarks/compare.py \
  --image vm/state/rynit-r61/artix.r61.s6.qcow2 \
  --against s6 --pairs 30 --timeout 45
```

All 30 pairs, attempt JSON/serial traces, statistics and the plot are in `raw/` and [`distribution.svg`](distribution.svg). The package deployment trace is `deploy.serial` with summary `deploy.json`. `SOURCE_SHA256SUMS` identifies the comparison and VM harness source; the production Rynit build source is recorded in the r61 package source manifest. Evidence checksums are in `SHA256SUMS`. `raw/configuration.json` records the QCOW2 chain, exact kernel and initramfs hashes, host and VM settings. If the temporary base has been cleared, a rebuilt image can be used for a new comparison, but it is a new experiment; don't merge it with these samples or claim an exact reproduction.

No game, GPU gaming test, physical display, or GPU passthrough was used.
