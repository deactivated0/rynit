# Production r61 adaptive-priority study

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

The current production Rynit `0.1.0-61` image completed 30 matched static/adaptive pairs under each of four conditions: idle, CPU, memory, and storage pressure. Each condition used the same 12 GiB QCOW2 base image (`SHA-256 3dcc30aa30d817ce7ccfd05a614fde0b982ac6619f93bc8cd27f0fd23009776f`), Artix kernel and initramfs hashes, four vCPUs, 4096 MiB, and a fixed two-job startup cap. Policy order alternated by pair. Three training boots per condition generated learned startup profiles before evaluation. Host cache eviction was not controlled. The exact 33-layer QCOW2 chain and each layer's SHA-256 digest are recorded in `raw/image-chain.json`.

The comparison isolates learned critical-path priority. Pressure-aware concurrency was held static, and adaptive priority could not exceed the same two-job cap. The workload was `schedule-lab.target`; it requires filesystem, hostname and loopback setup plus three chains of supervised services. CPU, bounded-memory, and synchronized-storage pressure were generated inside the guest. Each evaluation required every workload unit to reach readiness and the guest to shut down synchronously.

| Condition | Static target median (range; P95) | Adaptive target median (range; P95) | Adaptive minus static paired median (95% bootstrap interval) | Adaptive faster | Failed boots |
| --- | ---: | ---: | ---: | ---: | ---: |
| Idle | 5,032 ms (4,593–5,947; 5,660) | 5,644 ms (4,956–7,266; 6,960) | +599.5 ms (+441 to +771) | 4/30 | 0/60 |
| CPU | 5,812 ms (5,272–6,781; 6,690) | 5,957 ms (5,409–7,574; 6,584) | +195 ms (−61.5 to +315.5) | 11/30 | 0/60 |
| Memory | 5,384.5 ms (5,090–7,694; 6,320) | 5,908 ms (5,392–7,760; 7,749) | +511.5 ms (+275.5 to +630) | 6/30 | 0/60 |
| Storage | 5,506 ms (5,011–6,980; 6,458) | 5,379 ms (4,959–6,860; 6,453) | −148.5 ms (−280.5 to +99) | 17/30 | 0/60 |

Positive paired differences mean adaptive took longer. The 95% intervals are 5,000-resample bootstrap intervals for the paired median, using seed 61. The memory-pressure fixture recorded positive global PSI `some` deltas in all 60 evaluation boots. Training boots are additional and all 12 passed. Full means, standard deviations, minima, maxima, manager initialization, host-marker timing, and per-run values are in the machine-readable summaries and raw logs linked below.

Adaptive priority was significantly slower for this idle and memory workload. The CPU and storage intervals include zero, so those conditions do not establish a winner. Keep static scheduling as the default; the opt-in adaptive policy did not win consistently. These results cover one synthetic service graph and this 33-layer QCOW2 image on the Ryzen 5 3600 host. They are not a desktop, physical gaming, or init-system comparison. No GPU, passthrough, or game test was run.

## Recovery and image integrity

After the benchmark, the same production image booted the preserved Dinit recovery entry to `DINIT_RECOVERY_READY`; QEMU exited with status 0. `qemu-img check` reported no image errors. The test image is a 19.9 MiB linked QCOW2 and remains under `vm/state`; the raw scheduler runs remain under `benchmarks/runs`.

## Reproduction

The production package archives and their checksums are in `packaging/artifacts/2026-12-15-production-r61-artix`. Recreate the image and run all four profiles from the repository root:

```sh
export CARGO_TARGET_DIR=/dev/shm/rynit-target
vm/lab.py --timeout 180 deploy \
  --install-packages packaging/artifacts/2026-12-15-production-r61-artix \
  --linked --base vm/state/artix.sddm.r10.qcow2 \
  --output vm/state/artix.production-r61.qcow2
python3 benchmarks/schedule.py \
  --image vm/state/artix.production-r61.qcow2 \
  --pairs 30 --training 3 --cpus 4 --memory 4096 --jobs 2 \
  --timeout 45 --pressure idle cpu memory storage
```

The complete idle/CPU/memory runs are in `scheduler-20261215T182652Z-335210033`; the storage run is in `scheduler-20261215T180733Z-610543775`. Both recorded the same base, kernel and initramfs hashes. This report's `summary.json` combines those per-condition summaries. Verify the reports, samples and serial logs from this directory with `sha256sum -c SHA256SUMS`.
