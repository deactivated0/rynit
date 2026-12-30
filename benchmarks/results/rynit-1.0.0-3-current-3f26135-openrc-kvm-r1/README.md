# Rynit `1.0.0-3` versus OpenRC: current-source KVM comparison

This report contains 30 alternating pairs on one Artix Linux x86_64 console workload. All 60 boots reached their expected markers and shut down; there were no failed attempts.

## What the numbers say

On this workload, Rynit reached the required services and login prompt sooner than OpenRC. The paired uncertainty ranges for both checkpoints are below zero, and Rynit was faster in 30 of 30 service-readiness pairs and 27 of 30 login pairs. Rynit also reached the kernel poweroff marker sooner in all 30 pairs. OpenRC's PID 1 alone used less memory, while its full supervisor group used more memory than Rynit.

| What was timed | Rynit median | OpenRC median | Rynit minus OpenRC | Plain-language result |
| --- | ---: | ---: | ---: | --- |
| Guest kernel starts → PID 1-ready marker | 3.023 s | 3.624 s | −0.580 s [−0.795, −0.440] | Rynit faster in 28 of 30 pairs |
| PID 1-ready marker → `login:` prompt | 1.607 s | 1.741 s | −0.143 s [−0.285, −0.025] | Rynit faster in 21 of 30 pairs |
| QEMU launch → `login:` prompt | 5.813 s | 6.535 s | −0.735 s [−0.862, −0.474] | Rynit faster in 27 of 30 pairs |
| Manager starts → required test services ready | 0.480 s | 1.105 s | −0.646 s [−0.703, −0.596] | Rynit faster in 30 of 30 pairs |
| Shutdown request → kernel poweroff marker | 0.321 s | 1.189 s | −0.847 s [−1.182, −0.587] | Rynit faster in 30 of 30 pairs |
| Login prompt → usable shell prompt | Not measured | Not measured | — | Not tested |
| Service command response time | Not measured | Not measured | — | Not tested |

Times are medians. The bracket is a 95% uncertainty interval for the paired median difference. Negative differences favor Rynit. QEMU launches the guest kernel directly, so the QEMU-to-login time excludes firmware and bootloader time. The first timing rows have different clock boundaries; do not add them to reconstruct the QEMU-to-login result.

## Memory used by the supervisors

| Measurement after services were ready | Rynit median | OpenRC median | Difference | Result |
| --- | ---: | ---: | ---: | --- |
| PID 1 RSS | 3.39 MiB | 1.86 MiB | Rynit +1.53 MiB | OpenRC PID 1 is smaller |
| PID 1 PSS | 1.97 MiB | 0.28 MiB | Rynit +1.69 MiB | OpenRC PID 1 is smaller |
| Aggregate supervisor PSS | 1.97 MiB | 2.55 MiB | Rynit −0.58 MiB | Rynit group is smaller |
| Supervisor process count | 1 | 8 | — | OpenRC uses seven additional processes |

PSS divides shared memory pages between the processes using them. PID 1 memory alone does not include the other OpenRC supervisor processes; the aggregate row counts the whole supervisor group.

## More timing detail

Times below are milliseconds. “Fastest–slowest” is the observed range among 30 runs. SD means standard deviation. P95 is the nearest-rank 95th percentile; P99 is omitted because 30 runs are too few for a useful estimate.

| Timer | Init system | Median | Average | Fastest–slowest | SD | P95 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Kernel → PID 1-ready marker | Rynit | 3,023.493 | 3,066.089 | 2,395.590–3,992.458 | 368.349 | 3,881.544 |
| Kernel → PID 1-ready marker | OpenRC | 3,623.816 | 3,675.635 | 3,136.308–4,372.474 | 334.132 | 4,363.699 |
| PID 1-ready marker → login | Rynit | 1,607.362 | 1,639.459 | 1,214.162–2,336.375 | 252.657 | 2,124.538 |
| PID 1-ready marker → login | OpenRC | 1,740.898 | 1,792.030 | 1,454.373–2,325.127 | 209.620 | 2,263.402 |
| QEMU launch → login | Rynit | 5,813.128 | 5,764.362 | 4,567.728–6,923.161 | 478.178 | 6,476.600 |
| QEMU launch → login | OpenRC | 6,535.397 | 6,472.411 | 5,473.485–7,569.701 | 510.496 | 7,347.106 |
| Manager start → services ready | Rynit | 479.895 | 448.929 | 49.020–641.997 | 158.033 | 639.225 |
| Manager start → services ready | OpenRC | 1,104.750 | 1,099.813 | 965.662–1,199.527 | 53.155 | 1,191.618 |
| Shutdown request → kernel poweroff | Rynit | 321.074 | 349.686 | 89.058–1,092.895 | 240.286 | 854.066 |
| Shutdown request → kernel poweroff | OpenRC | 1,188.674 | 1,264.221 | 856.400–1,904.988 | 336.954 | 1,843.238 |

## Test setup and limits

- Rynit package `1.0.0-3`, built from source commit [`3f26135`](https://github.com/deactivated0/rynit/commit/3f26135eef3983c164216e855fb3754022a4f4e4).
- Both init systems used the same Artix guest image chain, kernel, initramfs, workload, four KVM vCPUs, 4 GiB RAM, and QEMU disk-cache mode `none`.
- Host: Ryzen 5 3600, QEMU 11.1.3, kernel `7.4.0-lfs-x86_64`. The host page cache and unrelated activity were not controlled; this was not the target CachyOS kernel or a physical native boot.
- The boot path loads the guest kernel directly and excludes firmware and bootloader time. Shutdown ends at the kernel poweroff marker.
- No desktop, GPU, passthrough, game, or FPS test was run.

## Data and plot

The [paired plot](paired.png) shows the 30 paired measurements. The [sanitized configuration](raw/configuration.json), [numeric samples](raw/samples.json), [summary statistics](raw/summary.json), [derived checkpoint statistics](raw/checkpoint-summary.json), and [SHA-256 checksums](raw/SHA256SUMS) are included. The JSON samples omit local paths, serial output, and transient worker PIDs. QCOW2 images and raw serial logs remain on Games2 and are not included here.
