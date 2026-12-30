# Rynit `1.0.0-3` versus runit: current-source KVM comparison

This report contains 30 alternating pairs on one Artix Linux x86_64 console workload. All 60 boots reached their expected markers and shut down; there were no failed attempts.

## What the numbers say

For this workload, the login and service-readiness intervals do not establish a winner. Rynit's paired median login time was 0.212 seconds lower, but the 95% range includes a small result favoring runit. Rynit reached the kernel poweroff marker sooner in all 30 pairs. Runit's PID 1 alone used less memory; its full supervisor group used more memory than Rynit.

| What was timed | Rynit median | runit median | Rynit minus runit | Plain-language result |
| --- | ---: | ---: | ---: | --- |
| Guest kernel starts → PID 1-ready marker | 2.356 s | 2.518 s | −0.238 s [−0.335, −0.012] | Rynit faster in 21 of 30 pairs |
| PID 1-ready marker → `login:` prompt | 1.307 s | 1.409 s | −0.109 s [−0.206, +0.024] | No clear winner |
| QEMU launch → `login:` prompt | 4.592 s | 4.755 s | −0.212 s [−0.583, +0.090] | No clear winner |
| Manager starts → required test services ready | 0.152 s | 0.146 s | +0.048 s [−0.139, +0.166] | No clear winner |
| Shutdown request → kernel poweroff marker | 0.339 s | 2.954 s | −2.517 s [−2.842, −2.155] | Rynit faster in 30 of 30 pairs |
| Login prompt → usable shell prompt | Not measured | Not measured | — | Not tested |
| Service command response time | Not measured | Not measured | — | Not tested |

Times are medians. Brackets show a 95% uncertainty interval for the paired median difference. Negative differences favor Rynit. QEMU launches the guest kernel directly, so firmware and bootloader time are excluded. The paired run alternates which init system boots first; the raw samples and plot preserve the full pattern.

## Memory used by the supervisors

| Measurement after services were ready | Rynit median | runit median | Difference | Result |
| --- | ---: | ---: | ---: | --- |
| PID 1 RSS | 3.33 MiB | 0.64 MiB | Rynit +2.69 MiB | runit PID 1 is smaller |
| PID 1 PSS | 1.91 MiB | 0.64 MiB | Rynit +1.27 MiB | runit PID 1 is smaller |
| Aggregate supervisor PSS | 1.91 MiB | 2.72 MiB | Rynit −0.80 MiB | Rynit group is smaller |
| Supervisor process count | 1 | 13 | — | runit uses 12 additional processes |

PSS divides shared memory pages among the processes using them. The aggregate row includes all supervisor processes; it is not a total-guest-memory measurement.

## More timing detail

Times below are milliseconds. “Fastest–slowest” is the observed range among 30 runs. SD means standard deviation. P95 is the nearest-rank 95th percentile; P99 is omitted because 30 runs are too few for a useful estimate.

| Timer | Init system | Median | Average | Fastest–slowest | SD | P95 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Kernel → PID 1-ready marker | Rynit | 2,356.487 | 2,311.168 | 1,500.373–3,073.461 | 352.641 | 2,954.352 |
| Kernel → PID 1-ready marker | runit | 2,517.660 | 2,518.503 | 1,329.595–3,286.052 | 387.705 | 3,225.268 |
| PID 1-ready marker → login | Rynit | 1,306.660 | 1,349.602 | 1,051.075–1,890.726 | 196.977 | 1,653.157 |
| PID 1-ready marker → login | runit | 1,408.764 | 1,394.401 | 1,071.413–1,806.646 | 174.772 | 1,667.102 |
| QEMU launch → login | Rynit | 4,591.692 | 4,566.454 | 3,629.976–5,763.860 | 539.273 | 5,429.103 |
| QEMU launch → login | runit | 4,755.261 | 4,812.738 | 3,474.890–6,116.286 | 554.130 | 6,045.346 |
| Manager start → services ready | Rynit | 152.488 | 163.778 | 39.042–630.131 | 126.946 | 275.220 |
| Manager start → services ready | runit | 146.057 | 140.593 | 43.622–258.562 | 78.283 | 254.405 |
| Shutdown request → kernel poweroff | Rynit | 339.304 | 399.623 | 119.336–1,132.628 | 277.434 | 1,011.854 |
| Shutdown request → kernel poweroff | runit | 2,954.098 | 2,949.771 | 1,958.867–4,170.909 | 564.205 | 3,867.005 |

## Test setup and limits

- Rynit package `1.0.0-3`, built from source commit [`3f26135`](https://github.com/deactivated0/rynit/commit/3f26135eef3983c164216e855fb3754022a4f4e4).
- Both init systems used the same Artix guest image chain, kernel, initramfs, workload, four KVM vCPUs, 4 GiB RAM, and QEMU disk-cache mode `none`.
- Host: Ryzen 5 3600, QEMU 11.1.3, kernel `7.4.0-lfs-x86_64`. Host page cache and unrelated host activity were not controlled; this was not the target CachyOS kernel or a physical native boot.
- Firmware and bootloader time are excluded. Shutdown ends at the guest kernel poweroff marker.
- No desktop, GPU, passthrough, game, or FPS test was run.

## Data and plot

The [paired plot](paired.png) shows all 30 paired measurements. The [sanitized configuration](raw/configuration.json), [numeric samples](raw/samples.json), [summary statistics](raw/summary.json), [derived checkpoint statistics](raw/checkpoint-summary.json), and [SHA-256 checksums](raw/SHA256SUMS) are included. The JSON samples omit local paths, serial output, and transient worker PIDs. QCOW2 images and raw serial logs remain on Games2 and are not included here.
