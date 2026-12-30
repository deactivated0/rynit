# Rynit `1.0.0-3` versus Dinit `0.23.0-1`: current-source KVM comparison

This report contains 30 alternating pairs of boots on the same Artix Linux x86_64 console workload. All 60 boots reached the expected markers and shut down; there were no failed attempts.

## What the numbers say

The login results do not prove that either init system boots faster in this test. Rynit's median time from QEMU launch to the login prompt was about 0.03 seconds lower, but the uncertainty range includes results favoring either side. Rynit reached the kernel poweroff marker sooner in all 30 pairs and used less PID 1 memory in all 30 pairs.

| What was timed | Rynit median | Dinit median | Rynit minus Dinit | Plain-language result |
| --- | ---: | ---: | ---: | --- |
| Guest kernel starts → PID 1-ready marker | 2.154 s | 2.340 s | −0.147 s [−0.372, +0.243] | No clear winner |
| PID 1-ready marker → `login:` prompt | 1.220 s | 1.241 s | −0.005 s [−0.110, +0.119] | No clear winner |
| QEMU launch → `login:` prompt | 4.265 s | 4.378 s | −0.030 s [−0.386, +0.340] | No clear winner |
| Manager starts → required test services ready | 0.110 s | 0.093 s | +0.035 s [−0.066, +0.073] | No clear winner |
| Shutdown request → kernel poweroff marker | 0.309 s | 1.599 s | −1.328 s [−1.431, −1.029] | Rynit was faster in 30 of 30 pairs |
| Login prompt → usable shell prompt | Not measured | Not measured | — | Not tested |
| Service command response time | Not measured | Not measured | — | Not tested |

Times are medians. The bracket is a 95% uncertainty interval for the paired median difference. Negative differences favor Rynit. If the interval includes zero, this run does not establish which system is faster for that event. The first two timing rows use guest and serial markers; timing checkpoints have different start boundaries, so do not add their medians to reconstruct the QEMU-to-login result.

## Memory used by PID 1

| Measurement after the test services were ready | Rynit median | Dinit median | Difference | Result |
| --- | ---: | ---: | ---: | --- |
| RSS (all mapped process pages) | 3.39 MiB | 4.20 MiB | −0.81 MiB | Rynit lower in all 30 pairs |
| PSS (shared pages divided among users) | 1.97 MiB | 2.94 MiB | −0.97 MiB | Rynit lower in all 30 pairs |

These numbers describe PID 1, not total guest memory. Each system had one supervisor process in this measurement.

## More timing detail

Values below are milliseconds. “Fastest–slowest” is the observed range among these 30 runs. SD means standard deviation. P95 is the nearest-rank 95th percentile; P99 is omitted because 30 runs are too few for a useful estimate.

| Timer | Init system | Median | Average | Fastest–slowest | SD | P95 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Kernel → PID 1-ready marker | Rynit | 2,153.522 | 2,204.050 | 1,541.395–2,925.507 | 343.072 | 2,919.517 |
| Kernel → PID 1-ready marker | Dinit | 2,339.709 | 2,312.067 | 1,484.792–3,091.370 | 432.384 | 3,077.228 |
| PID 1-ready marker → login | Rynit | 1,220.107 | 1,266.230 | 1,029.712–1,912.395 | 158.901 | 1,465.566 |
| PID 1-ready marker → login | Dinit | 1,241.449 | 1,256.856 | 1,065.464–1,571.425 | 129.087 | 1,476.498 |
| QEMU launch → login | Rynit | 4,265.120 | 4,342.320 | 3,465.002–6,004.552 | 490.444 | 4,964.136 |
| QEMU launch → login | Dinit | 4,377.528 | 4,405.029 | 3,627.170–5,794.728 | 597.567 | 5,693.487 |
| Manager start → services ready | Rynit | 109.992 | 128.005 | 40.081–649.101 | 107.097 | 215.104 |
| Manager start → services ready | Dinit | 92.916 | 111.160 | 36.109–202.082 | 63.758 | 201.158 |
| Shutdown request → kernel poweroff | Rynit | 308.699 | 331.667 | 89.155–847.862 | 211.211 | 814.687 |
| Shutdown request → kernel poweroff | Dinit | 1,599.310 | 1,622.107 | 1,114.066–2,251.031 | 312.661 | 2,167.966 |

## Test setup and limits

- Rynit package `1.0.0-3`, built from source commit [`3f26135`](https://github.com/deactivated0/rynit/commit/3f26135eef3983c164216e855fb3754022a4f4e4).
- Dinit package `0.23.0-1`.
- Ryzen 5 3600 host, QEMU 11.1.3 with KVM host CPU model, four vCPUs, and 4 GiB guest RAM.
- The host kernel reported by the run was `7.4.0-lfs-x86_64`, not CachyOS. This is a VM result, not a physical native boot.
- Both systems used the same Artix guest image chain, kernel, initramfs, service workload, and QEMU disk-cache mode (`none`). The host page cache and unrelated host activity were not controlled.
- QEMU loaded the guest kernel directly. Firmware and bootloader time are excluded. The QEMU launch-to-login figure is not a power-button-to-login time.
- Shutdown timing ends at the guest kernel poweroff marker; it is not a physical power-button measurement.
- No desktop, GPU, passthrough, game, or FPS test was run.

## Data and plot

The [paired plot](paired.png) shows all 30 paired measurements. The [sanitized configuration](raw/configuration.json), [numeric samples](raw/samples.json), [summary statistics](raw/summary.json), [derived checkpoint statistics](raw/checkpoint-summary.json), and [SHA-256 checksums](raw/SHA256SUMS) are included. The JSON samples omit local paths, serial output, and transient worker PIDs. QCOW2 images and raw serial logs remain on Games2 and are not included here.
