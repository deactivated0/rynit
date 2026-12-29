# Artix desktop scheduler study (30 matched pairs)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

Thirty alternating, matched KVM pairs compared the learned adaptive user
scheduler with static scheduling for an interactive Artix session. The
measured interval ran from authenticated serial login to the Wayland-ready
marker for Labwc, PipeWire, WirePlumber, and the polkit agent.

| Metric | Static | Adaptive |
| --- | ---: | ---: |
| Desktop-ready time, median | 5241 ms | 5292 ms |
| Desktop-ready time, mean | 5275 ms | 5222 ms |
| Desktop-ready time, range | 4835–6245 ms | 4602–5750 ms |
| Desktop-ready time, standard deviation | 316 ms | 351 ms |
| Desktop-ready time, P95 | 5770 ms | 5738 ms |
| User manager ready, median | 41 ms | 64 ms |
| Desktop process PSS, median | 45,002 KiB | 44,980 KiB |
| Desktop process threads, median | 18 | 18 |

The paired median was **−67.7 ms** (adaptive minus static), with a 95%
bootstrap interval of **−237.2 to +276.9 ms**; adaptive was faster in 16 of
30 pairs. The interval crosses zero and the manager-ready median was 23 ms
slower under adaptive scheduling. These results do not establish a repeatable
desktop-readiness improvement. Static remains the default; adaptive remains
available as an opt-in policy. The run had 60 successful evaluation boots and
zero failures.

![Paired desktop readiness differences](paired-readiness.svg)

## Configuration and limits

The host was an AMD Ryzen 5 3600 system running kernel `7.3.4-1-cachyos`.
QEMU 11.1.3 used KVM, host CPU passthrough, 4 vCPUs, 4096 MiB, the same
Artix guest image and kernel/initramfs for both policies, and QEMU's headless
Labwc/Pixman backend. Three persistent training boots recorded six startup
durations each. Evaluation alternated order, used a disposable snapshot for
every run, and reused the same trained backing image. Host cache eviction was
not controlled.

This measures software-rendered session readiness only. It says nothing about
FPS, frame-time consistency, physical GPU performance, visual output, or
input latency. Thirty pairs support reporting P95; P99 is omitted because this
sample is too small for a useful tail estimate. No comparison against another
init system was made.

## Reproduction and evidence

Run from the repository root:

```sh
python3 benchmarks/desktop_schedule.py \
  --image vm/state/artix.desktop-scheduler.r2.qcow2 \
  --training 3 --pairs 30 --timeout 90
python3 benchmarks/desktop_schedule_plot.py \
  benchmarks/runs/desktop-scheduler-<run-id> paired-readiness.svg
```

The image, kernel, initramfs, and trained overlay hashes, QEMU version, host
kernel/CPU, workload, policy order, and raw samples are recorded in
configuration.json, training.json,
samples.json, and summary.json. All 63 raw
serial logs and the trained QCOW2 overlay are retained in the
raw run directory.
The base image is `vm/state/artix.desktop-scheduler.r2.qcow2`.
