# Asynchronous service launch, r30

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This run compares synchronous and event-driven exec confirmation in the same Artix KVM image. Both modes use the same Rynit binary, guest kernel, initramfs, three socket workers and service graph. The order alternated across 30 pairs. The launch mode was queried from the live PID 1 over authenticated IPC after the readiness timestamp, then included in the drained workload record. The query therefore does not change the measured manager-to-readiness interval or PID 1 read-call count.

## Results

| Metric | Sync median (mean, SD, P95) | Async median (mean, SD, P95) | Paired sync minus async median | 95% median rank interval |
|---|---:|---:|---:|---:|
| Manager to workload ready | 29.183 (29.256, 2.383, 32.927) ms | 28.909 (28.755, 2.493, 32.248) ms | +0.553 ms | −0.898 to +1.233 ms |
| QEMU launch to login prompt | 2467.584 (2467.369, 13.072, 2492.456) ms | 2469.174 (2467.321, 15.265, 2491.450) ms | +0.995 ms | −12.304 to +6.856 ms |
| PID 1 RSS | 3048 (3057, 22, 3108) KiB | 3048 (3059, 26, 3112) KiB | 0 KiB | 0 to 4 KiB |
| PID 1 PSS | 1615 (1625, 22, 1676) KiB | 1615 (1627, 26, 1679) KiB | 0 KiB | 0 to 4 KiB |
| PID 1 read calls | 3760 (3760, 0.626, 3762) | 3782 (3782, 0.887, 3784) | −22 | −22 to −21 |

All 30 pairs completed without benchmark failures. The timing intervals include zero, so this run does not establish a boot-time advantage for either mode. The asynchronous mode used about 22 more PID 1 read calls at readiness. Neither result represents physical gaming performance. P99 is omitted because 30 samples do not resolve that tail reliably.

The separate blocked-exec VM test verifies control-plane responsiveness while the kernel holds executable permission, independent service startup, reload during launch, cancellation, startup deadlines, and kernel errno propagation. Both launch modes completed clean shutdown. Additional asynchronous-mode smoke, socket activation, forking, `sd_notify`, seccomp and native fstab/swap tests passed. The preserved Dinit recovery entry also booted to its ready marker. See `raw-run/` for all serial logs, per-boot JSON, paired samples, summary and VM configuration; `launch.svg` plots the paired values.

## Reproduce

From the repository root, rebuild the linked guest image and run the pairing:

```sh
python3 vm/lab.py deploy --build-in-guest --compare-guest --linked \
  --base vm/state/artix.sdnotify-final-r29.qcow2 \
  --output vm/state/artix.async-launch-r30.qcow2
python3 vm/lab.py test launch --image vm/state/artix.async-launch-r30.qcow2
python3 benchmarks/compare.py --launch --pairs 30 \
  --image vm/state/artix.async-launch-r30.qcow2
```

The archived configuration records host CPU and kernel, QEMU version, guest vCPUs and memory, cache policy, disk-chain hashes, kernel and initramfs hashes, and pair order. The image is a disposable linked QCOW2 child; the host init and boot configuration are not involved.
