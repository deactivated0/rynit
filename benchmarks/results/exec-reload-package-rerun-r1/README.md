# Matching-source ExecReload package-check rerun

This Artix TCG rerun uses the source snapshot from commit `2b02a115`, which
contains the original `TimeoutStartSec=500ms` failure case and the four re-exec
test fixtures required by that revision. The test assertion was temporarily
changed to print the captured `Output` if it failed. Its expected exit code,
stderr message, service state checks, and 500 ms setting were unchanged. The
guest still built the package and ran its tests from source; only the host-side
VM harness reused prebuilt lab helper executables from Games2.

## Result

The Artix package check completed successfully. All 332 Rust tests passed. The
52 manager integration tests passed in 64.71 seconds, including
`exec_reload_reports_failure_and_enforces_the_service_deadline`. The test did
not enter its diagnostic assertion, so this run captured no failure output.
Shell completion checks passed, QEMU exited with status 0, and `qemu-img check`
reported no image errors.

This is a non-reproduction, not a confirmed root-cause finding. The leading
hypothesis is that the original 500 ms deadline expired before the `false`
reload process was reaped under TCG scheduling. `TimeoutStartSec` directly
bounds reload hooks in the manager, and an expired deadline records the
distinct `ExecReload timed out` message ([deadline setup](../../../crates/rynit/src/manager/control.rs#L792),
[timeout result](../../../crates/rynit/src/manager/mod.rs#L3149)). That would
produce exit status 1 while failing the test's expected exit-status text. The
first failed trace did not print the `rynctl` `Output` value, so its stderr
cannot be recovered and this hypothesis is unconfirmed. The separate
50-attempt release-binary probe and this matching-source package rerun did not
reproduce the failure. The current source keeps the specific exit-status and
stderr assertions, gives the non-timeout case a 5 s deadline, and retains a
separate 100 ms timeout case.

## Configuration

- Source snapshot: `2b02a11576951cbeaef4faf4f06caa20715829b6`
- Package: `rynit 1.0.0-1`
- Guest: Artix Linux x86_64, Rust `1.101.0-1`
- QEMU: 11.1.3, TCG, q35, 4 vCPUs, 4096 MiB
- Workload: guest `makepkg` release build, full Rust package checks, shell completions
- Test suite: 52 manager integration tests; 52 passed, 0 failed
- GPU or game testing: not run
- Result trace SHA-256: `e9622f6ac0405201cf35384b55df9137b85c1e5141ec74f70ce9e6741cfc37cc`
- QCOW2 verification: `qemu-img check` passed

The raw trace, disposable image, and package archives remain in the Games2 VM
state directory and are not included in this repository.
