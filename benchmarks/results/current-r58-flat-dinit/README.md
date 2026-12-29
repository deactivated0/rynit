# Rynit 0.1.0-58 versus Dinit on a persistent flat Artix image

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Scope and setup

This is a 30-pair, alternating KVM comparison of the standard Rynit 0.1.0-58 release and Dinit 0.23.0-1. Both use the same Artix root image, kernel, initramfs, resources, and matched console workload. The workload waits for mounts, hostname, loopback, three supervised Unix socket workers, and serial getty readiness. `manager_to_ready_ms` measures manager entry through that marker; `login_ready_ms` includes QEMU startup and serial transport.

The image was derived directly from the persistent Artix/Dinit base using the saved release pacman packages. Its two-image chain is the comparison image (`ed0621d7e30d3a8b0750934e802f4746cf0a7867ddb0a68d075e124b94e4c2a1`) and `artix.base.qcow2` (`1bfdef5f159ac78a3bec9d8d5442199bfb738665ce7936254ec67f7d1a627c2e`). Guest kernel: Artix `7.3.6-artix1-1`; QEMU 11.1.3/KVM; four host-passthrough vCPUs; 4 GiB RAM; QEMU disk cache `none`. Host: AMD Ryzen 5 3600, CachyOS kernel `7.3.4-1`. Host cache state was uncontrolled; no cache eviction was performed.

All 30 pairs completed without a failed boot. Raw configurations, samples, per-attempt JSON, diagnostic records, and full serial logs are retained in `raw/compare-20261214T064350Z-541518339/`. The directory's `SHA256SUMS` verifies 183 files. The image passed `qemu-img check`; its backing chain remains entirely on Games2.

## Results

Paired values are Rynit minus Dinit. Negative values favor Rynit. A 95% median-rank interval that includes zero does not establish a readiness winner.

| Metric | Rynit median | Dinit median | Paired median difference | 95% interval | Rynit lower |
|---|---:|---:|---:|---:|---:|
| Manager to workload ready (ms) | 127.883 | 103.944 | +24.817 ms | −69.640 to +58.028 ms | 13/30 |
| Serial login ready (ms) | 3,757.329 | 3,627.996 | −23.687 ms | −393.297 to +424.109 ms | 15/30 |
| PID 1 RSS (KiB) | 3,092 | 4,212 | −1,120 KiB | −1,176 to −1,092 KiB | 30/30 |
| PID 1 PSS (KiB) | 1,611 | 2,889 | −1,278 KiB | −1,334 to −1,274 KiB | 30/30 |

Rynit was slower at the manager-ready paired median in this sample, but the interval includes both directions. Login readiness is also inconclusive. This run **does not establish that Rynit boots faster than Dinit**. Rynit used less PID 1 RSS and PSS in every pair. P99 is omitted for this 30-pair sample.

Manager-ready means were 157.336 ms for Rynit and 151.843 ms for Dinit; standard deviations were 127.124 and 105.876 ms; ranges were 34.904–512.999 and 33.935–464.093 ms; P95 values were 501.435 and 343.572 ms. Login-ready means were 3,696.786 and 3,696.093 ms; standard deviations were 360.584 and 490.996 ms; ranges were 2,705.113–4,498.628 and 2,748.986–4,753.166 ms; P95 values were 4,240.980 and 4,518.672 ms. These noisy host-side measurements should not be generalized to other images or machines.

The paired distributions are plotted in [manager-ready-pairs.svg](manager-ready-pairs.svg). The earlier 30-pair result on a deeper chain is separately documented in [current-r58-dinit](../current-r58-dinit/README.md); its timing values must not be combined with this flat-image run.

No desktop frame capture, game benchmark, GPU test, GPU passthrough, or physical gaming test was performed. This is a console service-readiness benchmark only.
