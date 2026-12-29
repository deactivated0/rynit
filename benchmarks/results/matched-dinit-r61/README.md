# Current-source production Rynit and Dinit comparison

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Thirty alternating paired QEMU/KVM boots completed on the same Artix guest image and boot files with no failed attempts. The installed Rynit packages are `0.1.0-61` built without the `vm-reexec-test` feature; Dinit is `0.23.0-1`. The shared workload waits for the console fixture's manager-ready marker, mounted filesystems, loopback, three Unix socket workers, and serial login. Native orderly shutdown was included.

The host was a Ryzen 5 3600 running CachyOS kernel `7.3.4-1-cachyos`; QEMU was 11.1.3 with 4 vCPUs and 4096 MiB. Both runs used the same kernel and initramfs hashes and an identical Artix root image. Host cache eviction was not performed. Full run configuration, disk and boot-file hashes, all 30 pairs, and every serial trace are retained in `raw/`.

| Metric | Rynit median | Dinit median | Rynit mean | Dinit mean | Rynit min–max | Dinit min–max | Rynit SD | Dinit SD | Rynit P95 | Dinit P95 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Manager to workload ready (ms) | 24.157 | 76.828 | 46.745 | 100.217 | 15.831–229.751 | 22.879–357.823 | 50.295 | 72.431 | 167.806 | 300.861 |
| Serial login ready (ms) | 2,979.413 | 3,214.657 | 3,061.106 | 3,243.887 | 2,630.501–3,732.660 | 2,788.359–3,894.283 | 288.532 | 330.455 | 3,651.644 | 3,841.172 |
| PID 1 RSS (KiB) | 3,318 | 4,236 | 3,313.333 | 4,224.133 | 3,252–3,388 | 4,124–4,240 | 51.870 | 23.780 | 3,388 | 4,240 |
| PID 1 PSS (KiB) | 1,822 | 2,902 | 1,819.267 | 2,890.467 | 1,756–1,892 | 2,790–2,909 | 52.468 | 23.938 | 1,892 | 2,908 |
| Request to kernel poweroff (ms) | 14.056 | 1,260.475 | 14.814 | 1,306.662 | 10.607–23.466 | 1,103.551–1,689.437 | 3.235 | 161.967 | 21.238 | 1,609.018 |

| Paired measure (Rynit minus Dinit) | Median difference | 95% median-rank interval | Pairs favoring Rynit |
|---|---:|---:|---:|
| Manager to workload ready | −46.983 ms | [−67.182, −32.190] ms | 26/30 |
| Serial login ready | −213.004 ms | [−435.733, +18.100] ms | 18/30 |
| PID 1 PSS | −1,080 KiB | [−1,102, −1,030] KiB | 30/30 |
| Request to kernel poweroff | −1,242.572 ms | [−1,351.359, −1,179.861] ms | 30/30 |

For this console workload, Rynit's manager-ready marker and PSS were lower; the paired interval for login readiness includes zero, so the run does not establish a login-readiness winner. Rynit completed its verified shutdown in a median 14 ms; the Dinit run used Artix's normal shutdown service chain, which took a median 1.26 seconds in this fixture. These measurements do not establish full boot, desktop, or general distribution performance. P99 is omitted because 30 samples are insufficient for the benchmark's P99 cutoff. No game, GPU test, or GPU passthrough was run.

The exact comparison overlay had SHA-256 `cca13af028c0feb07332ee8c0c4e850fd7957b02c19f02d546bf6b84f5187e4f`; its backing Artix image had SHA-256 `1bfdef5f159ac78a3bec9d8d5442199bfb738665ce7936254ec67f7d1a627c2e`. The overlay was temporary and is not retained because the available data volume could not fit another 2.9 GiB image. The root image can be rebuilt with the command below; the source hashes are in `SOURCE_SHA256SUMS`, while boot-file hashes and run configuration are in `raw/configuration.json`. The build/deploy serial trace is retained alongside this report.

```sh
mkdir -p vm/state/rynit-r61
RYNIT_LAB_STATE=vm/state/rynit-r61 PYTHONPATH=vm python vm/lab.py --timeout 120 deploy \
  --build-in-guest --compare-guest --linked \
  --base vm/state/artix.base.qcow2 \
  --output vm/state/rynit-r61/artix.r61.base.qcow2
mkdir -p vm/state/rynit-r61/installed/artix.r61.base.qcow2
cp vm/state/installed/artix.base.qcow2/vmlinuz \
  vm/state/rynit-r61/installed/artix.r61.base.qcow2/vmlinuz
cp vm/state/installed/artix.base.qcow2/initramfs \
  vm/state/rynit-r61/installed/artix.r61.base.qcow2/initramfs
RYNIT_LAB_STATE=vm/state/rynit-r61 RYNIT_BENCHMARK_RUNS=benchmarks/runs/matched-dinit-r61 \
  PYTHONPATH=vm python benchmarks/compare.py \
  --image vm/state/rynit-r61/artix.r61.base.qcow2 --against dinit --pairs 30 \
  --cpus 4 --memory 4096 --timeout 120 --shutdown
```

The raw paired statistics can be recomputed with `python benchmarks/compare.py --summarize-run benchmarks/results/matched-dinit-r61/raw`.

![Paired Rynit and Dinit distributions](distribution.svg)
