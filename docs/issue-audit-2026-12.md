# Fixed issue audit — 2026-12-26

Scope is frozen to the 16 findings below. No additional audit items were added.

| # | Finding | Classification | Outcome |
|---:|---|---|---|
| 1 | IPC timeout mismatch for reload, reload-or-restart and isolate | Confirmed bug | Fixed. `ipc::tests::control_timeouts_match_operation_cost` passed directly; workspace suite also passed. |
| 2 | Blocking filesystem operations inside PID 1 | Confirmed design limitation | Retained and documented: configuration loading, environment-file reads, state synchronization and filesystem shutdown can wait in the manager loop. Removing all such waits needs a separate I/O architecture change. |
| 3 | PID 1 panic handling and recovery | Confirmed bug | Fixed and validated. The panic-catching unit test passed directly and in the workspace suite. A disposable PID 1 panic injection reached the authenticated recovery shell and emitted its marker; the guest then powered off cleanly with QEMU exit status 0. The final VM test sends the password through QEMU serial input after the `sulogin` prompt and allows the prompt-to-read transition to finish. Earlier guest-side `/dev/console` probes displayed the password text but did not provide terminal input. Allocation aborts and failures while already unwinding remain unrecoverable. |
| 4 | Synchronous process launching that can stall supervision | Confirmed bug | Fixed. Async exec confirmation is the default; `rynit.launch=sync` remains an explicit compatibility override. `type_exec_start_pre_does_not_publish_readiness_before_main_exec` passed directly and in the workspace suite. |
| 5 | Process containment limitations without cgroup v2 | Design limitation | Retained and documented: the process-group fallback cannot contain descendants that create a new session. Full tree containment requires unified cgroup v2. |
| 6 | Potential PID reuse race in the gaming broker | Confirmed race | Fixed. `tests::kernel_returns_pidfd_for_authenticated_unix_peer` passed directly; the broker fails closed when authenticated peer pidfds are unavailable. |
| 7 | Limited log buffer and log loss under pressure | Bounded design limitation | Retained: the manager stores at most 96 records of up to 768 bytes each; eviction is counted and sequence gaps are reported to readers. Persistent logging remains in the separate worker. |
| 8 | Hardcoded restart limits | Confirmed configurability gap | Fixed. `config::tests::restart_budget_defaults_are_configurable_and_bounded` passed directly; parser, graph-cache and backoff regressions passed in the workspace suite. |
| 9 | Configuration reload restrictions for active services | Intentional safety restriction | Retained and documented: reload is transactional and refuses a definition or dependency-edge change for an active or transitional unit. |
| 10 | Incomplete systemd compatibility | Intentionally partial compatibility | Retained and documented: the translator rejects unsupported commands, options and semantics; full manager D-Bus and full unit compatibility are not claimed. |
| 11 | Emergency recovery dependency on `sulogin` | Confirmed packaging dependency gap | Fixed. The built core archive `.PKGINFO` declares `depend = util-linux`; all 7 Artix package archives built, passed pacman integrity checks, installed in the guest and were exported. |
| 12 | Missing physical hardware and GPU validation | Blocked by user constraint | No physical deployment, GPU test or passthrough was attempted. |
| 13 | Missing current-release performance benchmarks | Not measured | No current-source competitive benchmark was run. TCG results are functional checks only; no performance claim is made. |
| 14 | Limited distribution and architecture validation | Validation scope limitation | Artix Linux x86_64 was tested in disposable QEMU TCG VMs. Smoke boot/shutdown, Dinit recovery, cgroup delegation, labwc desktop readiness, PID 1 re-exec and authenticated panic recovery passed. The re-exec and panic runs used a feature-enabled test binary installed into a linked disposable image. A separate fixture-refresh deployment timed out before initramfs output after 600 seconds; the panic test passed against the already built disposable fixture. `/dev/kvm` exists as `root:root` mode `0660`, but this account has no access; no host permissions were changed. No other distribution or architecture was tested. |
| 15 | Dynamic library dependencies of portable binaries | Confirmed packaging characteristic | Current release binaries were rebuilt and inspected. They are dynamically linked against glibc (`libc.so.6`, `libpthread.so.0`, `libdl.so.2`); static linkage remains optional. |
| 16 | Restrictive build-script filesystem requirements | Intentional user-required constraint | Retained: VM state, temporary files, Cargo/XDG caches, PGO data and build output remain on Games2; the SSD was not used for those paths. |

## Validation environment

All VM files and caches were on Games2. A local Zig linker wrapper and QEMU 11.1.3 were used. `/dev/kvm` was present but inaccessible to this account (`root:root`, mode `0660`), so VM checks used TCG and provide no timing benchmark. No host packages, device permissions, bootloader or essential host configuration were changed.

- `cargo fmt --all --check`: passed.
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: passed.
- `cargo test --workspace --locked`: 381 passed, 0 failed.
- `cargo build --workspace --release --all-targets --locked`: passed.
- `python3 -m unittest vm.test_lab_state`: 23 passed, 0 failed.
- `vm-reexec-test` feature Clippy: passed; feature binary tests: 4 passed, 0 failed; feature release build: passed.
- Six targeted fix checks passed: five Rust regressions (IPC timeout, PID 1 panic catch, `Type=exec` readiness, peer pidfd, and configurable restart budget) plus the built core package's `util-linux` dependency metadata.
- Artix package build/export: all 7 archives present; pacman integrity checks and installation passed.
- Portable release ELF dependency inspection: all 14 executables resolved with `ldd`.
- Disposable Artix VM smoke: passed on the 240-second retry after the 120-second TCG timeout. The report recorded target readiness at 13.3 s and clean kernel poweroff at 86.6 s.
- Disposable Artix Dinit recovery: passed; serial login marker reached and QEMU exited 0.
- Disposable Artix cgroup delegation: passed; delegation target ready at 0.78 s, clean shutdown and QEMU exited 0.
- Disposable Artix labwc desktop session: passed; desktop ready at 60.5 s, clean teardown and QEMU exited 0. This was a virtual desktop readiness test, not a GPU performance test.
- Disposable Artix PID 1 re-exec: passed with the current feature-enabled test binary; target ready at 1.23 s, clean shutdown and QEMU exited 0.
- Disposable PID 1 panic recovery: passed. The serial log contains the injected panic and Rynit recovery diagnostic, then the authenticated `SUSHELL` marker; QEMU recorded clean kernel poweroff at 10.9 s and exited 0. The corrected harness replies through QEMU serial input after the prompt and allows the tty transition to settle.
- Three earlier panic/sulogin probes failed because they wrote input through guest `/dev/console`, which only displayed the bytes; none authenticated. The final serial-input test passed.
- Disposable fixture-refresh deployment: failed after the 600-second TCG timeout. Its serial log stopped at the first kernel line before initramfs output. The panic test used the previously built disposable fixture, which booted successfully.
- Competitive benchmarks, physical deployment and GPU passthrough: not run.

## Outcome counts

- Automated tests: 381 Rust workspace tests and 23 Python harness tests passed; 0 failed.
- Targeted fix checks: 6 passed.
- VM scenarios: 6 passed (smoke boot/service supervision/shutdown, Dinit recovery, cgroup delegation, labwc desktop readiness, PID 1 re-exec and authenticated panic recovery); 0 failed.
- Failed exploratory runs: 3 guest-console input probes timed out; 1 fixture-refresh deployment timed out after 600 seconds before initramfs output. The corrected panic test passed against the already built disposable fixture.
- KVM acceleration: blocked by `/dev/kvm` being inaccessible to this account (`root:root`, mode `0660`); functional VM checks used TCG.
- Artix packages: 7 built, integrity-checked and installed in the guest.
- Portable release binaries: 14 inspected; all dynamic dependencies resolved.
