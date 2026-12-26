# Fixed issue audit — 2026-12-26

Scope is frozen to the 16 findings below. No additional audit items were added.

| # | Finding | Classification | Outcome |
|---:|---|---|---|
| 1 | IPC timeout mismatch for reload, reload-or-restart and isolate | Confirmed bug | Fixed. Workspace test suite passed: 381 passed, 0 failed, including the IPC timeout regression. |
| 2 | Blocking filesystem operations inside PID 1 | Confirmed design limitation | Retained and documented: configuration loading, environment-file reads, state synchronization and filesystem shutdown can wait in the manager loop. Removing all such waits needs a separate I/O architecture change. |
| 3 | PID 1 panic handling and recovery | Confirmed bug | Fixed. `pid1_entry_catches_panics_for_emergency_recovery` passed in the workspace suite and in the `vm-reexec-test` feature binary suite. Allocation aborts and failures while already unwinding remain unrecoverable. |
| 4 | Synchronous process launching that can stall supervision | Confirmed bug | Fixed. Async exec confirmation is the default; `rynit.launch=sync` remains an explicit compatibility override. The new `Type=exec`/`ExecStartPre` readiness integration test passed, as did the workspace suite. |
| 5 | Process containment limitations without cgroup v2 | Design limitation | Retained and documented: the process-group fallback cannot contain descendants that create a new session. Full tree containment requires unified cgroup v2. |
| 6 | Potential PID reuse race in the gaming broker | Confirmed race | Fixed. Peer pidfd handling and the associated workspace tests passed; the broker fails closed when authenticated peer pidfds are unavailable. |
| 7 | Limited log buffer and log loss under pressure | Bounded design limitation | Retained: the manager stores at most 96 records of up to 768 bytes each; eviction is counted and sequence gaps are reported to readers. Persistent logging remains in the separate worker. |
| 8 | Hardcoded restart limits | Confirmed configurability gap | Fixed. Configurable restart limits, reset interval and maximum delay parser/cache/backoff regressions passed in the workspace suite. |
| 9 | Configuration reload restrictions for active services | Intentional safety restriction | Retained and documented: reload is transactional and refuses a definition or dependency-edge change for an active or transitional unit. |
| 10 | Incomplete systemd compatibility | Intentionally partial compatibility | Retained and documented: the translator rejects unsupported commands, options and semantics; full manager D-Bus and full unit compatibility are not claimed. |
| 11 | Emergency recovery dependency on `sulogin` | Confirmed packaging dependency gap | Fixed. `util-linux` is declared for the Artix core package; all 7 Artix package archives built, passed pacman integrity checks, installed in the guest and were exported. |
| 12 | Missing physical hardware and GPU validation | Blocked by user constraint | No physical deployment, GPU test or passthrough was attempted. |
| 13 | Missing current-release performance benchmarks | Not measured | No current-source competitive benchmark was run. TCG results are functional checks only; no performance claim is made. |
| 14 | Limited distribution and architecture validation | Validation scope limitation | Artix Linux x86_64 was tested in a disposable QEMU TCG VM. Smoke boot/shutdown, Dinit recovery, cgroup delegation and labwc desktop readiness passed. KVM was unavailable to this user and no other distribution or architecture was tested. The VM re-exec check did not pass: its test client did not observe the active target/control socket in the 2-second startup window. |
| 15 | Dynamic library dependencies of portable binaries | Confirmed packaging characteristic | Current release binaries were rebuilt and inspected. They are dynamically linked against glibc (`libc.so.6`, `libpthread.so.0`, `libdl.so.2`); static linkage remains optional. |
| 16 | Restrictive build-script filesystem requirements | Intentional user-required constraint | Retained: VM state, temporary files, Cargo/XDG caches, PGO data and build output remain on Games2; the SSD was not used for those paths. |

## Validation environment

All VM files and caches were on Games2. A local Zig linker wrapper and QEMU 11.1.3 were used; KVM access was unavailable, so VM checks used TCG and provide no timing benchmark. No host packages, bootloader or essential host configuration were changed.

- `cargo fmt --all --check`: passed.
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: passed.
- `cargo test --workspace --locked`: 381 passed, 0 failed.
- `cargo build --workspace --release --all-targets --locked`: passed.
- `python3 -m unittest vm.test_lab_state`: 22 passed, 0 failed.
- Artix package build/export: all 7 archives present; pacman integrity checks and installation passed.
- Disposable Artix VM smoke: passed on the 240-second retry after the 120-second TCG timeout. The report recorded target readiness at 13.3 s and clean kernel poweroff at 86.6 s.
- Disposable Artix Dinit recovery: passed; serial login marker reached and QEMU exited 0.
- Disposable Artix labwc desktop session: passed; desktop ready at 60.5 s, clean teardown and QEMU exited 0. This was a virtual desktop readiness test, not a GPU performance test.
- Competitive benchmarks, physical deployment and GPU passthrough: not run.
