# Rynit 1.0.0-3 versus Dinit 0.23.0-1: matched KVM console boot

This report records 30 alternating boot pairs on one Artix Linux x86_64 image. Both managers used the same guest kernel, initramfs, disk image, service definitions, four KVM vCPUs, and 4 GiB of guest memory. There were no failed boots.

## Results

Times are milliseconds. For the paired difference, the report subtracts Dinit from Rynit: a negative value means Rynit was faster. The bracket is a 95% median-rank interval. If it crosses zero, the run does not establish which system was faster at that checkpoint.

| What was timed | Rynit median | Dinit median | Paired difference (Rynit − Dinit) |
|---|---:|---:|---:|
| Linux kernel starts → PID 1 begins | 6,596.7 | 7,006.2 | −327.9 [−747.4, −109.7] |
| PID 1 begins → `login:` appears | 2,546.7 | 2,387.4 | +259.5 [+44.4, +387.6] |
| QEMU starts → `login:` appears | 11,518.4 | 11,639.2 | −243.9 [−491.6, +271.8] |
| Required benchmark services become ready | 1,252.9 | 1,174.4 | +78.9 [+55.3, +100.3] |
| Shutdown requested → kernel powers off | 334.3 | 1,946.1 | −1,613.2 [−1,812.1, −1,392.3] |

The complete boot-to-login interval includes zero, so this run does not establish an overall login-speed winner. Dinit reached this workload's ready marker sooner. Rynit powered off sooner in all 30 pairs and used less PID 1 memory in all 30 pairs.

| PID 1 memory after workload readiness | Rynit median | Dinit median | Paired difference (Rynit − Dinit) |
|---|---:|---:|---:|
| RSS (KiB) | 3,476 | 4,300 | −796 [−884, −764] |
| PSS (KiB) | 2,020.5 | 3,007 | −969 [−1,046, −927] |

RSS counts all pages mapped by the process, including shared pages. PSS divides shared pages among their users. These are PID 1 figures, not total guest memory use.

## More timing detail

Each cell lists median, mean, fastest-to-slowest range, standard deviation, and P95, in milliseconds. The benchmark uses the nearest-rank P95. It omits P99 because 30 samples are too few for a useful P99 estimate.

| Checkpoint | Rynit: median / mean / min–max / SD / P95 | Dinit: median / mean / min–max / SD / P95 |
|---|---:|---:|
| Kernel → PID 1 | 6,596.7 / 6,666.1 / 6,188.6–7,836.6 / 357.3 / 7,433.6 | 7,006.2 / 7,090.5 / 6,542.2–7,970.7 / 377.0 / 7,902.2 |
| PID 1 → login | 2,546.7 / 2,650.4 / 2,253.1–3,352.5 / 284.8 / 3,121.8 | 2,387.4 / 2,449.7 / 2,083.3–3,402.7 / 342.2 / 3,118.4 |
| QEMU start → login | 11,518.4 / 11,551.3 / 10,860.2–12,862.1 / 484.6 / 12,759.3 | 11,639.2 / 11,795.3 / 11,014.6–13,583.8 / 546.9 / 12,960.6 |
| Services ready | 1,252.9 / 1,253.9 / 1,195.7–1,358.7 / 36.2 / 1,319.3 | 1,174.4 / 1,180.0 / 1,097.5–1,306.5 / 53.5 / 1,295.9 |
| Shutdown complete | 334.3 / 325.8 / 169.4–408.4 / 46.3 / 386.9 | 1,946.1 / 1,944.9 / 1,471.8–2,574.2 / 312.3 / 2,559.5 |

The paired intervals assume the 30 pairs are independent. Host cache state and other host activity were not controlled, so the ranges describe this run and host session only.

## Test setup and limits

- Rynit package: `1.0.0-3`, built from source commit `e537c753007177ba96a6782bbae2593b21e89594`.
- Dinit package: `0.23.0-1`.
- Workload: mount filesystems, set the hostname, bring up loopback, start three supervised Unix-socket workers, and reach the serial login prompt.
- Boot path: QEMU loads the kernel directly using shared PID 1 pre-exec setup. It does not include firmware or bootloader time. “QEMU starts” is the host harness launch boundary, not a physical power-button measurement.
- Guest resources: four KVM vCPUs using QEMU's host CPU model and 4 GiB RAM.
- Host: AMD Ryzen 5 3600, Linux `7.4.0-lfs-x86_64`, QEMU 11.1.3. This is not the target CachyOS kernel.
- Host cache eviction was not performed. QEMU disk cache mode was `none`.
- Shutdown used each manager's native test path. Rynit reported a read-only root and zero managed mounts in all 30 runs. For Dinit, completion was detected at the kernel poweroff marker.
- The package predates two later code-only commits in the repository. This is a release-package measurement, not an exact build of the current checkout at `90192bc`.
- Shell login readiness, command response, graphical desktop readiness, GPU behavior, and game performance were not measured. No GPU or passthrough test was run.
- QCOW2 images, serial logs, and machine-local cache files remain on Games2 and are not included in this repository. The committed raw files contain the sanitized configuration, numeric samples, summary, and SHA-256 checksums only.

## Raw data

- [`raw/configuration.json`](raw/configuration.json): guest, host, package, workload, and ordered image/kernel fingerprints.
- [`raw/samples.json`](raw/samples.json): every pair's numeric measurements, without serial logs or local paths.
- [`raw/summary.json`](raw/summary.json): calculated distributions and paired intervals.
- [`raw/SHA256SUMS`](raw/SHA256SUMS): hashes for the three JSON files.
