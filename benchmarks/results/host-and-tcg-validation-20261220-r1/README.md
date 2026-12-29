# Host Rust and Artix TCG validation follow-up

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Date: 2026-12-20  
Scope: finish linked host all-feature Rust validation and recheck the saved Artix package image with headless TCG, including a guest-side PID 1 mapping snapshot. This is not a competitive boot benchmark or a release-readiness certification.

## Test updates and host results

The all-feature manager suite exposed two environment-sensitive assertions. The `ExecStartPost` check assumed `/proc/PID/exe` would end in `sleep`, but this host implements `/usr/bin/sleep` as a BusyBox symlink; the check now waits for and compares the canonical executable. The asynchronous `ExecReload` cancellation check now uses line-bearing start/cancel markers and waits for the termination marker instead of depending on a short fixed delay.

With those checks, `cargo test --locked --offline --workspace --all-features` passed **301 tests, 0 failed, 0 ignored** across 18 test binaries. The run used Rust 1.100.0 with PGO instrumentation required by the all-feature `pgo-dump` target. Since the host has no `cc` or `ar`, a locally stored Zig 0.17.1 driver and archive tool under `$RYNIT_WORKSPACE/vm/state/tools/` supplied those build steps; its caches, Rust target directory, temporary output, and profiles all stayed on Games2. The Zig driver linked against the host GNU libc with unresolved shared-library references allowed; a PAM link probe also ran successfully on the host before the test run.

Strict `cargo clippy --locked --offline --workspace --all-targets --all-features -- -D warnings` and `cargo fmt --all -- --check` passed. Production Rust behavior was not changed in this follow-up; the source edit is limited to integration-test assumptions.

The Python harnesses were also rerun with `TMPDIR` and `XDG_CACHE_HOME` on Games2: all **159 VM tests** and **82 benchmark tests** passed.

## Artix functional checks

The existing `artix-current-source-r68-tcg-r3.qcow2` image was opened through QEMU's disposable snapshot mode. The 639.9 MiB QCOW2 passed `qemu-img check` after the runs. QEMU 11.1.3 used the lab's multithreaded TCG path with display disabled. The image itself predates the test-only source edit described above.

| Check | Observed result |
|---|---|
| Rynit smoke | `smoke.target`; manager init 576 ms; target ready 1,414 ms; orderly shutdown; root read-only; zero managed mounts; no forced cleanup; QEMU status 0 |
| Dinit recovery | `DINIT_RECOVERY_READY`; recovery login prompt; QEMU status 0 |
| Dinit desktop | Authenticated login, Labwc and PipeWire session readiness, and clean logout; QEMU status 0 |
| Rynit desktop | `interactive-lab.target`, authenticated login, Labwc and PipeWire session readiness, and clean logout; QEMU status 0 |
| Rynit PID 1 mapping snapshot | 36 mappings; 3,936 KiB RSS / 2,607 KiB PSS; orderly poweroff, root read-only, zero managed mounts, QEMU status 0 |

The desktop and mapping checks used the same r68 image and TCG VM configuration. The mapping totals were cross-checked against `/proc/1/smaps_rollup`. The executable mappings accounted for 1,332 KiB RSS/PSS, glibc mappings for 1,468 KiB RSS / 391 KiB PSS, and the heap for 348 KiB RSS/PSS. The aspirational under-2-MiB RSS and under-1-MiB PSS targets remain unmet. The snapshot is one functional diagnostic, not a paired performance measurement. Timing fields are retained in the raw JSON as functional diagnostics only; they must not be compared with KVM results or used to claim boot performance.

## Blocking scope

Opening `/dev/kvm` returned `EACCES` for this user. Host permissions and configuration were left unchanged. Therefore the pending same-baseline runit and systemd desktop studies, fresh KVM profiling, and release-candidate KVM validation remain open. No GPU gaming test or GPU passthrough was run.

## Evidence

- All-feature workspace test log
- Strict Clippy log
- VM harness test log
- Benchmark harness test log
- Isolated manager regression reruns
- Rynit smoke serial log
- Dinit recovery serial log
- Rynit desktop JSON and serial log
- Dinit desktop JSON and serial log
- PID 1 mapping profile serial log
- QCOW2 chain metadata
- Artifact checksums
