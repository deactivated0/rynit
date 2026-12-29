# Production r61 pressure-aware concurrency study

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This study compares the default static startup cap with the opt-in PSI-aware concurrency cap on the same production Artix image. The learned priority policy was held static in both arms, so these data isolate concurrency admission. The runs were performed on 2026-12-16–17 and resumed after an interrupted storage profile.

## Result

Positive differences mean adaptive readiness was slower. The interval is a two-sided 95% bootstrap interval for the median of the per-pair differences. Percentiles use nearest rank; P99 is omitted because each profile has fewer than 100 observations.

| Pressure | Static median / P95 (ms) | Adaptive median / P95 (ms) | Paired median difference (ms) | 95% interval (ms) | Trace-valid pairs |
| --- | ---: | ---: | ---: | ---: | ---: |
| Idle | 2949.5 / 3934 | 2944 / 3100 | +6 | [-51.5, +44] | 30 |
| CPU pressure | 3120 / 3571 | 3513 / 3802 | +412 | [+230, +507] | 31 |
| Memory pressure | 2955 / 3153 | 3398 / 3885 | +409 | [+305, +520] | 31 |
| Storage pressure | 3312.5 / 3516 | 3339 / 3473 | -26.5 | [-73, +5.5] | 30 |

![Paired readiness differences](paired-deltas.svg)

The idle and storage intervals include zero, so neither condition establishes a readiness winner. Under CPU pressure adaptive was 412 ms slower at the paired median (interval +230 to +507 ms); under memory pressure it was 409 ms slower (+305 to +520 ms). Adaptive reduced the minimum admitted jobs from four to one in every CPU and memory boot, but that did not improve this workload's target-ready time. The measurements support retaining static concurrency as the default. They do not compare Rynit with another init system and do not establish a general boot-time advantage.

## Method and configuration

- Guest: Artix x86_64, production Rynit `0.1.0-61`, `schedule-lab.target`, identical QCOW2 backing chain for both policies.
- Host: AMD Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`; QEMU 11.1.3 with KVM and `-cpu host`.
- Guest resources: 4 vCPUs, 4096 MiB RAM, configured startup cap 4; 60-second boot deadline.
- 31 alternating pair IDs per pressure condition. The random seed is 83. Each timed boot uses a QEMU snapshot overlay.
- Static priority was fixed with `rynit.schedule=static`. The comparison is `rynit.concurrency=static` versus `adaptive`; the adaptive policy samples global CPU/memory PSI while a launch candidate is waiting.
- Pressure conditions: no extra workers (idle), CPU workers, bounded-memory workers, and synchronized storage writes. Every trace-valid memory run recorded positive global PSI `some` pressure.
- The measurement is the guest `schedule-lab.target` readiness marker. It is not firmware, bootloader, desktop, or login readiness. Host page-cache state was uncontrolled; no cache eviction was performed.

## Excluded attempts and data integrity

There is one idle static failure among 62 attempts: pair 9 timed out at 60 seconds before PID 1 reached the readiness marker. Its serial trace ends during ext4 journal recovery. It is retained in the raw data and excluded from successful timing summaries; it is not evidence of a Rynit startup failure.

Storage pair 17 static has a JSON record reporting target readiness at 3307 ms and a clean QEMU exit, but its serial trace is zero bytes. That result is excluded from trace-backed single-arm and paired statistics. The adaptive pair 17 attempt ended with a zero-byte trace and no result JSON; the file is preserved under `storage/interrupted/`, and the adaptive half was rerun. Supplemental pair 31 gives storage 30 complete trace-validated pairs. Idle also has 30 complete pairs after pair 31; CPU and memory have 31 each. No failed attempt or missing trace was silently dropped.

No GPU, passthrough, game, or physical gaming test was run. The results do not measure gaming performance.

## Artifacts

The benchmark command was:

```sh
python3 benchmarks/concurrency.py \
  --image vm/state/artix.production-r61.qcow2 \
  --pairs 31 --cpus 4 --memory 4096 --jobs 4 --timeout 60 \
  --pressure idle cpu memory storage \
  --resume benchmarks/runs/concurrency-20261215T194408Z-516689624
```

The exact configuration, 33-layer image-chain hashes, profile summaries, per-attempt JSON, and serial traces are retained in the raw run directory. The raw configuration, overall summary, and storage interruption note are linked directly. Verify report and raw artifact hashes from the workspace root with:

```sh
sha256sum -c benchmarks/results/concurrency-production-r61-r1/checksums.sha256
```
