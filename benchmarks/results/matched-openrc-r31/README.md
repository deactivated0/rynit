# Matched Rynit and OpenRC comparison

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Scope and setup

Thirty alternated pairs ran on a single isolated Artix Linux x86-64 KVM image with 4 vCPUs, 4096 MiB RAM, VirtIO storage/network, and the same shared console workload: mounted filesystems, loopback, three Unix socket workers, and a serial login. Both variants used the same kernel and initramfs, direct boot setup, identical service readiness marker, and native shutdown measurement. OpenRC was `0.64.4-1`; Rynit was `0.1.0-31`. Host CPU was an AMD Ryzen 5 3600, host kernel `7.3.4-1-cachyos`, and QEMU `11.1.3`. Host caches were uncontrolled.

The OpenRC image was repaired in the isolated Artix helper VM using e2fsck. The final repair pass returned status 0; `qemu-img check` reported no errors. The resulting image's SHA-256 is recorded in `configuration.json`. The report includes the repair trace, image check, and successful Dinit recovery boot from the same image. No boot attempt reported an error, and every run recorded a clean shutdown and kernel poweroff.

## Results

| Measure | Rynit median | OpenRC median | Paired median (Rynit − OpenRC) | 95% median-rank interval |
|---|---:|---:|---:|---:|
| Manager entry to workload ready | 287.2 ms | 479.2 ms | −86.6 ms | −622.5 to +78.8 ms |
| QEMU launch to serial login | 4320.0 ms | 4608.6 ms | −417.3 ms | −861.4 to +225.0 ms |
| PID 1 PSS | 1627 KiB | 287 KiB | +1338.5 KiB | +1336 to +1340 KiB |
| Aggregate supervisor PSS | 1627 KiB | 2702 KiB | −1075 KiB | −1079 to −1071 KiB |
| Native poweroff | 296.5 ms | 1252.8 ms | −994.7 ms | −1085.1 to −830.5 ms |

Each metric has 30 valid pairs. Neither readiness metric establishes a winner because its paired interval includes zero. Rynit used more memory in the PID 1 process alone, while the aggregate of all supervisor processes used less PSS for this workload. Rynit powered off faster in all 30 pairs. These findings describe this Artix console workload and do not establish a general speed ranking.

The JSON summary contains mean, standard deviation, minimum, maximum, P95, paired direction counts, and paired intervals. P99 is omitted because 30 observations do not support a useful P99 estimate.

## Reproduction

From the repository root, with the preserved VM image under `vm/state`:

```sh
python3 benchmarks/compare.py --against openrc --pairs 30 --shutdown \
  --image vm/state/artix.compare-openrc-r31-flat.qcow2
```

The run's per-attempt JSON and serial traces are preserved in `raw/`; `samples.json` records every paired result. `distribution.svg` visualizes paired values. `SHA256SUMS` covers this report's evidence files. The OpenRC installation trace includes its signed package verification and package hash. The base image and deployment artifacts remain under `vm/state/` on `$RYNIT_STORAGE`.
