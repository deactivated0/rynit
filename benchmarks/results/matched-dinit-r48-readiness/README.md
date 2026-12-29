# Matched Rynit/Dinit readiness run (Artix KVM, Rynit 0.1.0-48)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This current-source 30-pair run uses a readiness gate that waits for the three supervised workers, mounts, loopback setup, and an active serial getty before emitting the measurement record. The previous matched-console fixture emitted that record before getty readiness, so its manager-to-ready measurements do not represent this readiness criterion; this run supersedes those readiness figures for the workload.

## Method

- 30 alternating Rynit/Dinit pairs on one Artix Linux image, 4 vCPUs and 4096 MiB RAM, with the same kernel and initramfs.
- The ready one-shot depends on `getty`, `a`, `b`, and `c`; getty depends on mounts and hostname, while `b` depends on loopback. The ready marker is written after those dependencies reach active state, just before the final measurement one-shot exits.
- The comparator measures manager entry to that helper marker, serial login readiness, PID 1 RSS/PSS, and PID 1 read-call count. QEMU snapshots were used; host cache eviction was not controlled.
- The host was a Ryzen 5 3600 running CachyOS kernel `7.3.4-1-cachyos`; QEMU was 11.1.3. The guest kernel was Artix `7.3.8-artix1-1`.
- The run attempted 30 pairs. One Dinit attempt timed out after 60 seconds; that failed attempt is retained. The paired statistics use the other 29 complete pairs.

## Results

| Metric | Rynit median (mean, min–max, SD, P95) | Dinit median (mean, min–max, SD, P95) | Paired Rynit − Dinit median (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload-ready marker (ms) | 15.053 (15.768, 14.273–23.147, 2.300, 21.294) | 17.540 (18.567, 16.806–43.730, 4.874, 18.885) | **−2.613** (−3.196 to −2.315) |
| Serial login readiness (ms) | 2258.679 (2265.164, 2226.649–2474.207, 43.630, 2288.522) | 2258.419 (2262.783, 2235.127–2299.994, 16.608, 2299.572) | −9.373 (−14.264 to +5.944) |
| PID 1 PSS (KiB) | 1552 (1557, 1488–1620, 34.186, 1617) | 2895 (2889, 2786–2907, 22.276, 2903) | −1342 (−1350 to −1322) |
| PID 1 read calls | 2278 (2279, 2278–2281, 0.775, 2280) | 2228 (2229, 2228–2231, 0.783, 2230) | +50 (+50 to +51) |

Rynit reached the workload-ready marker sooner in 25 of 29 pairs; Dinit was sooner in 4. The login-readiness interval spans zero, so this run does not establish a login-readiness winner. In all 30 Rynit traces, median per-unit timing was 1 ms start/10 ms ready for loopback (8.803 ms observed process-to-reap) and 3 ms start/11 ms ready for mounts (7.545 ms process-to-reap). These process-to-reap durations include creation and signal/reap observation delay. Rynit used less PID 1 PSS in all 29 complete pairs, but made 50 more PID 1 read calls at the median. The result applies only to this small console workload and VM setup; it does not establish desktop, physical boot, or gaming performance.

## Reproduction and raw evidence

From the repository root, with the same image chain available:

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm \
RYNIT_BENCHMARK_RUNS=$HOME/.cache/rynit-vm/benchmark-runs \
python3 benchmarks/compare.py \
  --image $HOME/.cache/rynit-vm/artix.compare-dinit-r48-readiness.qcow2 \
  --against dinit --pairs 30 --timeout 60 --unit-timings
```

- `configuration.json` and `summary.json` contain the machine-readable setup and statistics.
- `raw/` retains all attempt JSON and serial traces, including the timed-out Dinit attempt.
- The guest image was `artix.compare-dinit-r48-readiness.qcow2` (SHA-256 `3ff92323f464c59bf128d40892855369b24b53a6ba8688bcd515f1c10791a779`), based on `artix.compare-dinit-r48-observed.qcow2` and `artix.compare-dinit-r44-flat.qcow2`. Kernel and initramfs SHA-256 values are recorded in `configuration.json`.
- Fixture and analyzer tests cover the readiness dependency gate for Rynit, Dinit, s6, OpenRC, runit, and systemd. Runtime validation in this report covers Rynit and Dinit only.
