# Matched Rynit and runit comparison

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Scope and setup

Thirty alternated pairs ran on an isolated Artix Linux x86-64 KVM image with 4 vCPUs, 4096 MiB RAM, VirtIO storage/network, the same shared console workload (mounted filesystems, loopback, three Unix socket workers), serial login, and native shutdown measurement. Rynit was `0.1.0-31`; runit was `2.3.1-2`. Both used the same kernel and initramfs and direct-boot comparison harness. The host was a Ryzen 5 3600 with kernel `7.3.4-1-cachyos`; QEMU was `11.1.3`; host caches were uncontrolled.

The comparison image is a linked QCOW2 overlay over the same Rynit/Dinit Artix base used by the current Dinit study. e2fsck returned 0, `qemu-img check` passed, and Dinit recovery booted from the deployed image. Both variants completed all 30 boots and poweroffs with no failed attempts. The disk chain and boot artifacts are SHA-256 recorded in `configuration.json`.

## Results

| Measure | Rynit median | runit median | Paired median (Rynit − runit) | 95% median-rank interval |
|---|---:|---:|---:|---:|
| Manager entry to workload ready | 421.6 ms | 342.4 ms | +67.8 ms | −6.5 to +103.8 ms |
| QEMU launch to serial login | 4494.5 ms | 4500.1 ms | −191.9 ms | −439.0 to +102.5 ms |
| PID 1 PSS | 1635 KiB | 983 KiB | +652 KiB | +640 to +660 KiB |
| Aggregate supervisor PSS | 1635 KiB | 2373.5 KiB | −739.5 KiB | −757 to −731 KiB |
| Native poweroff | 463.2 ms | 2632.4 ms | −2192.1 ms | −2332.7 to −2026.6 ms |

Each metric has 30 valid pairs. The readiness intervals include zero, so this comparison does not establish a startup winner. Rynit used more memory in the PID 1 process alone but less aggregate supervisor PSS for this service graph. Rynit powered off faster in every pair. These findings apply only to the tested Artix console workload and do not establish an overall init-system ranking.

The JSON summary records means, standard deviations, minimums, maximums, P95, paired directions and intervals. P99 is omitted because 30 observations do not support a useful P99 estimate.

## Reproduction

```sh
python3 benchmarks/compare.py --against runit --pairs 30 --shutdown \
  --image vm/state/artix.compare-runit-r31-linked.qcow2
```

Per-attempt JSON and serial traces are in `raw/`; `samples.json` and `summary.json` hold the machine-readable observations. The deployment trace includes Artix package signature verification and the runit package hash. `image-check.txt` records filesystem, disk-chain and recovery evidence. `distribution.svg` visualizes the paired measurements. `SHA256SUMS` verifies all report artifacts. The disk image remains under `vm/state/` on `$RYNIT_STORAGE`.
