# Atomic pidfd launch microbenchmark in Artix KVM, r1

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

**Result: clone3 was faster in this process-creation microbenchmark. This does not establish a service-start, boot, shutdown, or init-system advantage.**

The Artix guest ran 30 alternating pairs of 1,000 child launches per mode. `clone3(CLONE_PIDFD)` measured a 67.327 µs median per child, compared with 73.766 µs for `fork()` followed by `pidfd_open()`. The paired median difference was −7.101 µs (95% median-rank interval −9.183 to −5.782 µs); clone3 was faster in 29 of 30 pairs. Each timed batch includes process creation, pidfd acquisition, child exit, `waitpid`, and pidfd close. The raw per-pair samples are retained in [`clone3-pairs.csv`](raw/clone3-pairs.csv).

This supports keeping the clone3 path for both its atomic PID identity and lower measured primitive cost on this VM/kernel configuration. It does not show that Rynit services or system boots start 9.6% faster: this is a tight process-creation loop, not an init-to-service or boot comparison. The 95% median-rank interval assumes independent pairs; sequential samples in one guest can share host load and timing drift. P99 is omitted because 30 pairs do not support it.

## Configuration

- Date: 2026-12-17.
- Host: AMD Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`.
- QEMU `11.1.3`, `q35,accel=kvm`, `-cpu host`, four vCPUs, 4 GiB RAM.
- Artix guest kernel `7.3.8-artix1-1`, VirtIO QCOW2 and VirtIO networking.
- Rust benchmark compiled as static PIE with `rustc 1.100.0`, `-O -C debuginfo=0 -C target-feature=+crt-static`.
- 100 warm-up launches per path; 30 retained pairs; 1,000 launches per path per pair; order alternated.
- The benchmark ran in a `Console=yes` verifier while the fresh debug PID 1 supervised two live sleep probes. Its standalone source is `benchmarks/clone3_primitive.rs`.
- The debug-only `vm-clone3-trace` marker confirms Rynit itself successfully returned from `clone3(CLONE_PIDFD)` with the pidfd.
- All VM images, overlays, seeds, logs, Cargo caches, and benchmark outputs stayed on `$RYNIT_STORAGE`. No physical GPU, passthrough, game, or gaming test was involved.

## Results

| Path | Median (mean) | SD | Min–max | P95 |
| --- | ---: | ---: | ---: | ---: |
| `clone3(CLONE_PIDFD)` | 67.327 (68.048) µs | 4.983 µs | 61.211–81.405 µs | 79.031 µs |
| `fork()` + `pidfd_open()` | 73.766 (76.513) µs | 9.067 µs | 66.922–107.963 µs | 97.868 µs |

The paired clone3-minus-fork median was −7.101 µs (mean −8.465 µs, range −35.855 to +0.017 µs, 29 lower / 1 higher). Its exact 95% median-rank interval was −9.183 to −5.782 µs. The final functional run also started both service probes, reached `clone3-lab.target`, shut down without force with root read-only and zero managed mounts, then booted Dinit recovery through the serial login. Dinit reached login at 100.865 seconds in that run; a separate same-overlay recovery retry reached it in 25.303 seconds. Those wall times varied and are not compared as performance results.

One earlier full attempt completed a separate set of 30 pairs but its Dinit phase exceeded the original 120-second timeout; that attempt's sample trace was overwritten by the final run and is excluded. The saved overlay passed a recovery-only retry, and the final full run passed after the harness gave Dinit recovery a 240-second timeout. The 30-pair result above comes only from the fully successful final run.

## Reproduce

From the repository root, with QEMU/KVM available and Games2 mounted at `$RYNIT_STORAGE`:

```sh
CARGO_HOME=$RYNIT_WORKSPACE/vm/state/cargo-home \
CARGO_TARGET_DIR=$RYNIT_WORKSPACE/target \
PYTHONPATH=vm python3 vm/lab.py --timeout 120 test clone3 \
  --image vm/state/artix.gamemode-integration-r1.qcow2
```

The harness builds the debug PID 1 and statically linked benchmark helper, runs the 30 paired samples inside an Artix guest, verifies orderly Rynit shutdown, and boots Dinit recovery from the same disposable QCOW2 overlay. Successful overlays are removed; failed overlays remain under VM state for diagnosis. `lab.py` rejects images outside Games2 state.

## Evidence and limits

- Rynit serial trace, [paired samples](raw/clone3-pairs.csv), and runner JSON
- Dinit recovery trace and JSON and separate recovery retry
- Focused Rust launch tests and 86 passing VM harness tests
- Run configuration and hashes and SHA-256 manifest

This microbenchmark measures the host Artix kernel exposed to an x86-64 KVM guest. It does not measure full service readiness, production package startup, competitive boot time, physical-game performance, or GPU behavior. Broader production readiness and the overall Rynit roadmap remain open.
