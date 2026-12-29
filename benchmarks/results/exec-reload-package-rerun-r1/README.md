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

This is a non-reproduction, not a confirmed root-cause finding. A previously
unlisted retained trace, `artix.compare-rynit-current-r1-deploy.serial`, narrows
the original failure: it panicked at `manager.rs:1062:5`, on the assertion that
`failed.stderr` contained `ExecReload exited with status 1`. The preceding
assertion at line 1061 checked `failed.status.code() == Some(1)`, so that check
passed. The trace did not print `failed.stderr`, leaving the actual message
unknown. Its SHA-256 is
`d2fe768afcd6472e1e7608552325a70dd8758ae03128f3051b3d10c1cb9d81cb`.

Deadline expiry is one possible explanation: `TimeoutStartSec` bounds reload
hooks in the manager, and an expired deadline records the distinct
`ExecReload timed out` message ([deadline setup](../../../crates/rynit/src/manager/control.rs#L792),
[timeout result](../../../crates/rynit/src/manager/mod.rs#L3149)). That path
also returns status 1, so it fits the two assertions' observed outcomes, but
the missing stderr means the hypothesis is not verified. The separate
50-attempt release-binary probe and matching-source package rerun did not
reproduce the failure. A later source revision restored the non-timeout case's
original 500 ms deadline and made both assertions print the captured
`Output` on failure; a subsequent 59-test host manager run with 32 test threads
also passed. See the [parallel host run](../exec-reload-parallel-host-r1/README.md).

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

## Follow-ups with the original 500 ms deadline

A disposable Artix TCG run used current source `d09c391` and restored the
original `TimeoutStartSec=500ms` value in the non-timeout `ExecReload` case.
The assertion printed the captured `rynctl` output if it failed. The filtered
package check ran all 53 manager integration tests serially; all 53 passed,
including the original case, in 63.97 seconds. Shell completion checks also
passed. This is another non-reproduction and does not establish the original
failure's root cause.

That first follow-up stopped after the test checks while building the VM helper
executables. A helper added after source snapshot `2b02a115` invoked Cargo from
`/` without a workspace manifest, producing `could not find Cargo.toml`. The
guest helper now passes the explicit manifest path. A second Artix TCG
deployment from the already-updated image validated the fix: the same 53
manager tests passed in 62.63 seconds, shell completions passed, the fixture
examples built, and the deployment reached `RYNIT_DEPLOY_COMPLETE`. QEMU
exited 0 and `qemu-img check` passed. The helper examples took 6 minutes 11
seconds to compile under TCG. The VM's `success_ms` value is deployment elapsed
time, not a boot-readiness measurement.

The `ExecReload` control source is byte-identical between `2b02a115` and
`d09c391`; the manager change in between only adjusted log-source capacity.
Two passes with the original 500 ms deadline make a deterministic reload
implementation defect unlikely, but the original trace did not preserve the
failed command's stderr. The deadline-expiry hypothesis remains unconfirmed.

- Source baseline: `d09c391`; the tested follow-up included the guest manifest
  path fix and temporary test-only restoration of the 500 ms deadline.
- Guest test result: manager integration tests 53 passed, 0 failed; shell
  completions passed.
- Deployment result after the fix: `RYNIT_DEPLOY_COMPLETE`, QEMU status 0,
  QCOW2 check passed.
- Failed pre-fix helper trace SHA-256:
  `1b7ce5f696c9eb9b8a811ff3c564c34e59cd58a8b0e9b8cb859e6e8f1ba3f987`.
- Fixed deployment trace SHA-256:
  `d20e07780e48d591148dc3f0ed87a953539333c88662874fe0a38f6e3a6f1f16`.
- GPU/game test: not run.
- Raw traces, VM images, and package archives remain under Games2, not in this
  repository.
