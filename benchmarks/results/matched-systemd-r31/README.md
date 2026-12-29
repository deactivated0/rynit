# Matched Rynit and systemd comparison

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Scope and setup

Thirty alternated pairs ran on the same isolated Arch Linux x86-64 guest image with 4 vCPUs, 4096 MiB RAM, VirtIO storage/network, mounted filesystems, loopback, three Unix socket workers, serial login, and native shutdown measurement. The comparison used systemd `262.2-1`, Rynit `0.1.0-31`, QEMU `11.1.3`, and the same Artix kernel and initramfs. Systemd requires systemd libraries and userspace, so the root filesystem differs from the Artix comparisons; this distribution difference is material and is retained in the machine-readable configuration. Host CPU was a Ryzen 5 3600 with kernel `7.3.4-1-cachyos`; host caches were uncontrolled. A headless serial console was used for systemd.

The isolated Arch image was provisioned from the signed Arch bootstrap archive. `qemu-img check` passed and the image SHA-256 is recorded in `configuration.json`. Both sides completed all 30 boots and shutdowns without failed attempts.

## Results

| Measure | Rynit median | systemd median | Paired median (Rynit − systemd) | 95% median-rank interval |
|---|---:|---:|---:|---:|
| Manager entry to workload ready | 174.7 ms | 2492.8 ms | −2243.9 ms | −2450.2 to −2152.7 ms |
| QEMU launch to serial login | 3458.6 ms | 5842.6 ms | −2638.9 ms | −3029.4 to −2355.3 ms |
| PID 1 PSS | 1680.5 KiB | 14025 KiB | −12334.5 KiB | −12351 to −12303 KiB |
| Native poweroff | 203.8 ms | 620.5 ms | −489.6 ms | −598.3 to −307.3 ms |

Every metric has 30 paired observations. All 30 pairs favored Rynit on measured workload readiness and aggregate supervisor PSS. Rynit had shorter measured poweroff in 25 of 30 pairs; the paired interval also remained below zero. This comparison shows a result for this console workload on different root filesystems sharing the same kernel and initramfs. It does not establish a broad ranking across distributions, desktop profiles, or hardware.

The JSON summary includes means, standard deviations, minima, maxima, P95, paired direction counts, and intervals. P99 is omitted because 30 samples do not support a useful P99 estimate.

## Reproduction

```sh
python3 vm/lab.py --timeout 180 prepare-systemd \
  --base vm/state/artix.compare-dinit-r31-flat.qcow2 \
  --output vm/state/artix.compare-systemd-r31.qcow2
python3 benchmarks/compare.py --against systemd --pairs 30 --shutdown \
  --image vm/state/artix.compare-systemd-r31.qcow2
```

The raw per-attempt JSON and serial traces are in `raw/`; `samples.json` and `summary.json` retain the observations. The provisioning serial log and image check preserve setup evidence. `distribution.svg` visualizes paired measurements. `SHA256SUMS` verifies this report. The image and boot artifacts remain under `vm/state/` on `$RYNIT_STORAGE`.
