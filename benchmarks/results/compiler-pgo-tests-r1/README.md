# Test-derived PGO evaluation

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This matched 30-pair Artix KVM study compares the portable fat-LTO Rynit build with a same-source build using LLVM profile-guided optimization trained by the workspace test suite. Boot order alternated in every pair. Both variants used the same Artix kernel, initramfs, service graph, four vCPUs, 4096 MiB, VirtIO disk and QEMU/KVM setup. Host cache and background work were uncontrolled.

## Result

Differences are candidate minus reference. The candidate is test-derived PGO.

| Measure | Fat-LTO reference median | PGO candidate median | Paired difference (95% median-rank interval) |
| --- | ---: | ---: | ---: |
| Manager to service readiness | 15.283 ms | 18.030 ms | +0.717 ms (−0.680 to +5.972 ms) |
| PID 1 PSS at readiness | 1,657 KiB | 1,745 KiB | +76 KiB (+32 to +102 KiB) |
| Stripped binary size | 1,152,728 B | 1,238,320 B | +85,592 B |

The readiness interval spans zero and the PGO binary is larger. The PSS increase is positive across its interval, with PGO using more PSS in 24 pairs, less in 5 and equal in 1. These results do not support adopting this test-derived profile. The selected fat-LTO release profile remains unchanged. This single test-training scheme does not establish that every possible PGO training workload is ineffective.

## Training and limits

Rust 1.100.0 / LLVM 23.1.5 instrumented `cargo test --workspace --locked` with `-Cprofile-generate`; 318 raw profiles were merged using `llvm-profdata 23.1.5`. The PGO candidate was built with `-Cprofile-use` and the same Cargo release settings as the reference. Exact merged profile data and stripped binaries are included here. The instrumented Rust workspace suite passed.

The profile comes from unit, manager integration and package tests, not a live instrumented PID 1 boot. PID 1 normally reboots the guest instead of exiting to flush LLVM counters, so this is not an ideal production boot profile. It still gives a reproducible test-derived candidate and shows no benefit for the workload it learned. No physical Zen 2 or gaming performance is represented.

## Raw evidence

`configuration.json` records toolchain, source/harness hashes, image-chain hashes, binary hashes, test counts and commands. `samples.json`, `summary.json`, all per-boot JSON files and serial logs preserve the matched run. The merged `training-profile.profdata` and both exact stripped executables are included. `SHA256SUMS` covers every artifact.

Reproduce the VM pair run with `python3 benchmarks/compare.py --image <prepared-image> --builds --pairs 30 --timeout 45`. The paired data is recomputed by `benchmarks/compare.py --summarize-run <run-directory>`.
