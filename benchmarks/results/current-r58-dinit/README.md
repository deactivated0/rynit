# Current-source Rynit 0.1.0-58 versus Dinit

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Scope and setup

This is a 30-pair KVM comparison of the standard Rynit release build against Dinit on one Artix guest image. Rynit `0.1.0-58` was built inside Artix with the normal PKGBUILD release profile; the debug-audit build was excluded. All 30 alternating pairs booted both managers successfully. The workload waits for mounts, hostname, loopback, three supervised Unix socket workers, and the serial getty. `manager_to_ready_ms` is measured from manager entry to that workload marker. Login readiness includes serial-console transport.

The guest used the same Artix `7.3.8-artix1-1` kernel, initramfs, 4 host-passthrough vCPUs, 4 GiB RAM, and QCOW2 chain for both managers. QEMU was 11.1.3/KVM on an AMD Ryzen 5 3600 host running CachyOS kernel `7.3.4-1`; QEMU disk cache was `none`. Host cache state was uncontrolled and no host cache eviction was performed. The chain names and hashes, kernel/initramfs hashes, per-attempt JSON, and full serial traces are in `raw/release-compare-30/`.

The matched console run does not measure graphical desktop readiness, shutdown, GPU behavior, frame rates, or physical gaming. No GPU test or passthrough was run.

## Results

All 30 pairs completed with zero failed boots. The paired difference is Rynit minus Dinit; negative values mean Rynit was faster or used less memory.

| Metric | Rynit median | Dinit median | Paired median difference | 95% median-rank interval | Direction |
|---|---:|---:|---:|---:|---|
| Manager to workload ready (ms) | 14.221 | 29.827 | −7.405 ms | −42.903 to +0.194 ms | Rynit lower in 20/30; no established winner |
| Serial login ready (ms) | 2,289.940 | 2,293.924 | −5.530 ms | −54.478 to +82.481 ms | Rynit lower in 16/30; no established winner |
| PID 1 PSS (KiB) | 1,612 | 2,894 | −1,283.5 KiB | −1,306 to −1,282 KiB | Rynit lower in all 30 pairs |
| PID 1 RSS (KiB) | 3,108 | 4,228 | −1,122 KiB | −1,144 to −1,116 KiB | Rynit lower in all 30 pairs |

The readiness distributions had substantial outliers. Manager-ready means were 78.891 ms for Rynit and 82.240 ms for Dinit; standard deviations were 150.660 ms and 119.018 ms. The observed ranges were 12.201–568.807 ms and 19.247–518.225 ms, with P95 values 533.719 ms and 359.029 ms. Login-ready means were 2,418.521 ms and 2,366.025 ms, with standard deviations 311.281 ms and 157.942 ms. The paired manager-ready interval crosses zero, and login readiness is inconclusive, so this run does **not** establish that Rynit boots faster than Dinit. P99 is omitted because the project does not treat 30 samples as enough for a meaningful P99 estimate.

The paired chart is [manager-ready-pairs.svg](manager-ready-pairs.svg). Full distributions and all attempted boots are retained under `raw/`; `raw/SHA256SUMS` verifies them.

## Build profile and diagnostics

The release packages and guest package-check transcript are in the package artifact directory. The guest PKGBUILD check passed with 124 core tests, 36 manager integration tests, and utility/CLI/completion checks.

An earlier 30-pair run used the image built with `--debug-manager-audit`, which enables release debug assertions. It is retained under `raw/debug-audit-compare-30/` as a diagnostic and is excluded from the release results. A separate instrumented 30-pair run under `raw/release-unit-timings-30/` captured per-unit startup records: Rynit's loopback service took about 46–52 ms in two slow samples, while Dinit also had a 537 ms outlier. The instrumented run is not used for the headline timing comparison and does not explain the other outliers.

A follow-up attempt to build a shallow release image directly from the original Artix base stalled in the guest during Cargo's crate fetch/build phase, with no serial or disk progress and closed HTTPS connections. I stopped that disposable overlay after confirming the base remained unchanged. Its serial log is `raw/shallow-build-stalled.serial`. The successful comparison therefore uses the five-image v8 chain recorded in the config; two of its backing layers are in volatile `/tmp`, so rebuild the image chain after a host reboot. The source, release packages, and benchmark evidence are persistent on Games2.

These results are one Artix/KVM console workload. They do not establish performance across other service graphs, distributions, desktop sessions, or physical hardware.
