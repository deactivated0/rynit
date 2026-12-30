# Rynit `1.0.0-3` versus s6: current-source KVM comparison

This report contains 30 alternating pairs on one Artix Linux x86_64 console workload. All 60 boots reached their expected markers and shut down; there were no failed attempts.

## What the numbers say

Rynit reached the required services sooner than s6 in this workload: 28 of 30 pairs favored Rynit, and the paired uncertainty range did not cross zero. Login time did not establish a winner. Rynit reached the kernel poweroff marker sooner in all 30 pairs. s6's PID 1 alone used less memory than Rynit, but the full s6 supervisor group used more memory.

| What was timed | Rynit median | s6 median | Rynit minus s6 | Plain-language result |
| --- | ---: | ---: | ---: | --- |
| Guest kernel starts → PID 1-ready marker | 2.802 s | 3.207 s | −0.312 s [−0.552, −0.091] | Rynit faster in 22 of 30 pairs |
| PID 1-ready marker → `login:` prompt | 1.560 s | 1.500 s | +0.082 s [−0.111, +0.213] | No clear winner |
| QEMU launch → `login:` prompt | 5.265 s | 5.533 s | −0.195 s [−0.513, +0.173] | No clear winner |
| Manager starts → required test services ready | 0.316 s | 0.740 s | −0.418 s [−0.617, −0.318] | Rynit faster in 28 of 30 pairs |
| Shutdown request → kernel poweroff marker | 0.207 s | 3.545 s | −3.226 s [−3.430, −3.127] | Rynit faster in all 30 pairs |
| Login prompt → usable shell prompt | Not measured | Not measured | — | Not tested |
| Service command response time | Not measured | Not measured | — | Not tested |

Times are medians. Brackets show a 95% uncertainty interval for the paired median difference. Negative differences favor Rynit. QEMU launches the guest kernel directly, so firmware and bootloader time are excluded. The checkpoint rows use different clock boundaries; do not add them to reconstruct the QEMU-to-login time.

## Memory used by the supervisors

| Measurement after services were ready | Rynit median | s6 median | Difference | Result |
| --- | ---: | ---: | ---: | --- |
| PID 1 RSS | 3.39 MiB | 2.21 MiB | Rynit +1.18 MiB | s6 PID 1 is smaller |
| PID 1 PSS | 1.97 MiB | 0.55 MiB | Rynit +1.42 MiB | s6 PID 1 is smaller |
| Aggregate supervisor PSS | 1.97 MiB | 4.16 MiB | Rynit −2.19 MiB | Rynit group is smaller |
| Supervisor process count | 1 | 18 | — | s6 uses 17 additional processes |

PSS divides shared memory pages among the processes using them. The aggregate row counts all supervisor processes, not total guest memory.

## More timing detail

Times below are milliseconds. “Fastest–slowest” is the observed range among 30 runs. SD means standard deviation. P95 is the nearest-rank 95th percentile; P99 is omitted because 30 runs are too few for a useful estimate.

| Timer | Init system | Median | Average | Fastest–slowest | SD | P95 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Kernel → PID 1-ready marker | Rynit | 2,802.432 | 2,930.084 | 2,399.434–3,891.418 | 382.762 | 3,646.456 |
| Kernel → PID 1-ready marker | s6 | 3,207.219 | 3,208.544 | 2,363.397–3,910.636 | 356.672 | 3,902.188 |
| PID 1-ready marker → login | Rynit | 1,560.116 | 1,584.123 | 1,139.577–2,168.160 | 275.942 | 1,958.776 |
| PID 1-ready marker → login | s6 | 1,499.819 | 1,536.702 | 1,180.416–2,203.060 | 225.473 | 1,935.490 |
| QEMU launch → login | Rynit | 5,265.370 | 5,388.692 | 4,184.738–7,335.082 | 739.689 | 7,091.164 |
| QEMU launch → login | s6 | 5,533.175 | 5,633.268 | 4,597.482–7,316.535 | 691.059 | 7,296.849 |
| Manager start → services ready | Rynit | 315.917 | 308.265 | 47.938–755.047 | 215.511 | 660.076 |
| Manager start → services ready | s6 | 740.165 | 708.893 | 319.061–845.988 | 115.874 | 824.096 |
| Shutdown request → kernel poweroff | Rynit | 207.254 | 334.977 | 97.761–1,541.461 | 306.038 | 849.178 |
| Shutdown request → kernel poweroff | s6 | 3,545.198 | 3,582.010 | 3,208.331–4,314.963 | 292.148 | 4,117.910 |

## Test setup and limits

- Rynit package `1.0.0-3`, built from source commit [`3f26135`](https://github.com/deactivated0/rynit/commit/3f26135eef3983c164216e855fb3754022a4f4e4).
- Both init systems used the same Artix guest image chain, kernel, initramfs, workload, four KVM vCPUs, 4 GiB RAM, and QEMU disk-cache mode `none`.
- Host: Ryzen 5 3600, QEMU 11.1.3, kernel `7.4.0-lfs-x86_64`. Host page cache and unrelated activity were not controlled; this was not the target CachyOS kernel or a physical native boot.
- Firmware and bootloader time are excluded. Shutdown ends at the guest kernel poweroff marker.
- No desktop, GPU, passthrough, game, or FPS test was run.

## Data and plot

The [paired plot](paired.png) shows the 30 paired measurements. The [sanitized configuration](raw/configuration.json), [numeric samples](raw/samples.json), [summary statistics](raw/summary.json), [derived checkpoint statistics](raw/checkpoint-summary.json), and [SHA-256 checksums](raw/SHA256SUMS) are included. The JSON samples omit local paths, serial output, and transient worker PIDs. QCOW2 images and raw serial logs remain on Games2 and are not included here.
