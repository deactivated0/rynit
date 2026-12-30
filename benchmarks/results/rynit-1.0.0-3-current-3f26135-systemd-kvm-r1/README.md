# Current-source Rynit `1.0.0-3` versus systemd, matched Arch Linux workload

30 alternating pairs compared Rynit `1.0.0-3` from source commit `3f26135` with upstream systemd `262.2-1` on the recorded image chain and matched console workload. 30 pairs completed; failed attempts: Rynit 0, systemd 0. Native poweroff was requested after workload readiness and login.

The guest used 4 host-passthrough vCPUs and 4 GiB RAM on QEMU emulator version 11.1.3 with KVM. The host was an AMD Ryzen 5 3600 6-Core Processor running kernel `7.4.0-lfs-x86_64`. QEMU disk cache mode was `none`; host cache state was uncontrolled. The exact disk image and serial traces remain in the local Games2 evidence directory and are not included in the public repository.

## Results

| Metric | Rynit: median (mean; min–max; SD; P95/P99 when supported) | systemd: median (mean; min–max; SD; P95/P99 when supported) | Paired Rynit minus systemd: median; 95% median-rank interval |
| --- | ---: | ---: | ---: |
| Manager entry to workload ready (ms) | median 217.960; mean 202.100; min–max 35.663–519.955; SD 124.840; P95 388.967 | median 2163.711; mean 2189.988; min–max 2052.165–2375.816; SD 82.692; P95 2360.146 | median -1994.263; mean -1987.888; min–max -2246.802–-1723.597; SD 139.902; P95 -1725.600 |
| QEMU launch to login prompt (ms) | median 3994.226; mean 3920.254; min–max 2709.680–4960.665; SD 521.435; P95 4772.186 | median 5737.417; mean 5829.802; min–max 4826.085–6637.951; SD 486.543; P95 6610.197 | median -1825.144; mean -1909.549; min–max -3112.602–-962.165; SD 595.969; P95 -1004.279 |
| Native poweroff after request (ms) | median 266.434; mean 284.105; min–max 29.324–790.140; SD 205.536; P95 667.121 | median 935.080; mean 953.951; min–max 473.397–1736.980; SD 349.470; P95 1616.814 | median -664.160; mean -669.846; min–max -1452.973–+243.824; SD 407.192; P95 -130.088 |
| PID 1 RSS (KiB) | median 3388.0; mean 3370.5; min–max 3236.0–3524.0; SD 89.4; P95 3524.0 | median 15394.0; mean 15389.9; min–max 15284.0–15476.0; SD 53.7; P95 15472.0 | median -12030.0; mean -12019.3; min–max -12212.0–-11832.0; SD 112.4; P95 -11864.0 |
| PID 1 PSS (KiB) | median 1949.0; mean 1932.2; min–max 1809.0–2085.0; SD 88.6; P95 2085.0 | median 13843.0; mean 13840.5; min–max 13733.0–13931.0; SD 52.8; P95 13917.0 | median -11917.0; mean -11908.3; min–max -12102.0–-11726.0; SD 109.4; P95 -11757.0 |
| Aggregate supervisor PSS (KiB) | median 1949.0; mean 1932.2; min–max 1809.0–2085.0; SD 88.6; P95 2085.0 | median 13843.0; mean 13840.5; min–max 13733.0–13931.0; SD 52.8; P95 13917.0 | median -11917.0; mean -11908.3; min–max -12102.0–-11726.0; SD 109.4; P95 -11757.0 |

Workload readiness: Rynit faster in 30/30 pairs; paired median -1994.263 [-2063.837, -1923.103] ms. Login readiness: Rynit faster in 30/30 pairs; paired median -1825.144 [-2313.815, -1653.996] ms. Poweroff: Rynit faster in 29/30 pairs; paired median -664.160 [-923.104, -410.441] ms.

Rynit's shutdown was checked for an unforced exit and a read-only root in every successful pair. The systemd read-only marker was checked in every successful pair where the comparator provides one.

The aggregate-supervisor measurement counts 1 Rynit supervisor process and 1 systemd supervisor process.

This systemd comparison uses the recorded Arch root with the same Artix kernel/initramfs; the userspace distribution difference limits interpretation.

In plain terms, Rynit reached this workload-ready marker in 0.218 seconds at the median, compared with 2.164 seconds for systemd. Login appeared in 3.994 seconds versus 5.737 seconds, and poweroff took 0.266 seconds versus 0.935 seconds after the request. PID 1 PSS was 1.90 MiB for Rynit and 13.52 MiB for systemd. These are matched console-workload results, not full default-service, desktop, or gaming boots. The 30 raw pair records and serial logs remain on Games2 and are not included in the public repository. P99 values are omitted because 30 pairs do not support a useful estimate.
