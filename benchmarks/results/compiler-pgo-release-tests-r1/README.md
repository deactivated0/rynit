# Release-test-trained PGO evaluation

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This second 30-pair Artix KVM study trains LLVM PGO with the optimized release-mode workspace suite, then compares that same-source candidate against portable fat LTO with no PGO. It follows the exploratory default-test-profile run in [compiler-pgo-tests-r1](../compiler-pgo-tests-r1/README.md). Both builds use Rust 1.100.0 / LLVM 23.1.5 and identical Cargo release settings apart from the PGO profile. Boot order alternated in all 30 pairs on the same Artix image, kernel, initramfs, service graph and QEMU setup. Host cache and background activity were uncontrolled. All pairs completed with no failures. The same prepared image also booted Dinit recovery to the serial login (`qemu_status=0`).

## Results

Differences are PGO candidate minus fat-LTO reference.

| Measure | Fat-LTO reference median | PGO candidate median | Paired difference (95% median-rank interval) |
| --- | ---: | ---: | ---: |
| Manager to service readiness | 20.428 ms | 22.682 ms | +1.915 ms (−0.812 to +8.494 ms) |
| PID 1 PSS at readiness | 1,657 KiB | 1,705 KiB | +36 KiB (+24 to +52 KiB) |
| Stripped binary size | 1,152,728 B | 1,220,928 B | +68,200 B |

The readiness interval crosses zero, with PGO slower in 18 pairs and faster in 12. PGO used more PSS in 25 pairs and less in 5. The readiness series contains substantial host-noise outliers: candidate P95 was 216.789 ms and maximum 223.848 ms; reference P95 was 72.306 ms and maximum 550.751 ms. These are retained in all per-boot records. The data does not support enabling PGO. The consistent PSS increase and larger binary are costs without an established readiness benefit.

## Training and limits

The workspace tests ran in Cargo's optimized release profile with `-Cprofile-generate`; 314 raw profiles were merged with LLVM 23.1.5. The candidate was built with `-Cprofile-use`. The full instrumented release test suite passed. The merged training profile and exact stripped binaries are included.

Optimized tests better match release code generation than the exploratory debug-test profile, but still do not reproduce a representative boot. A live instrumented PID 1 boot profile remains open. This result does not represent physical Zen 2 or gaming performance.

## Raw evidence

`configuration.json` records toolchain, source and harness hashes, image-chain hashes, binary hashes, test counts and commands. `samples.json`, `summary.json`, every per-boot JSON record and serial log preserve the 30 alternating pairs. Deployment logs, merged profile data, exact stripped executables and `SHA256SUMS` are included. Recompute the summary with `python3 benchmarks/compare.py --summarize-run <run-directory>`; the prepared guest is recorded in the configuration and retained under `$HOME/.cache/rynit-vm/` on the test host.
