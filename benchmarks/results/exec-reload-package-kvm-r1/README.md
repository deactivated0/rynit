# ExecReload package check with separated deadlines

## Change

The immediate-failure fixture uses `ExecReload=/usr/bin/false` to test nonzero
exit-status reporting. Its `TimeoutStartSec` is 5 seconds, giving the helper a
wide scheduling window on emulated or loaded guests. The separate timeout
fixture still runs `ExecReload=/usr/bin/sleep 5` with a 100 ms deadline and
requires the `ExecReload timed out` response. The exit-code, exact error-text,
and service-active assertions remain in place. No production manager code
changed.

## Artix KVM verification

- Artix Linux x86_64, QEMU/KVM, host CPU, 4 vCPUs, 4096 MiB RAM.
- Rust `1.101.0-1`; package `rynit 1.0.0-3`.
- Eight sequential exact manager-test runs passed (8/8).
- The full Artix `makepkg check()` passed 375 tests, including all 60 manager
  integration tests and `exec_reload_reports_failure_and_enforces_the_service_deadline`.
- Bash/Zsh/Fish shell-completion checks passed.
- `rynctl` compiler-profile output and exit-code checks passed.
- The deployment validated 148 units and 119 ordering edges; QEMU exited 0
  and `qemu-img check` reported no image errors.
- No GPU or gaming test was run.

The full package check's test harness totals were 287 library tests, 8
`rynalyze`, 8 `rynctl`, 1 `rynit`, 2 `rynit-fsck`, 2 `rynit-service-ready`, 3
`rynlog`, 1 `rynlogd`, 60 manager integration, and 3 `rynctl_sleep` tests; all passed.
Harnesses with zero tests are omitted from the total.

## Historical failure limit

The original Artix failure trace shows `rynctl reload` returned status 1 and
then failed the assertion for `ExecReload exited with status 1`. That trace
did not include the captured stderr. The different timeout message fits the
observed status and the old 500 ms fixture deadline, but it cannot be
confirmed from the original run. Previous Artix stress repetitions did not
reproduce the failure. The 5 second fixture adjustment prevents the
non-timeout assertion from sharing a tight deadline; it is a test reliability
correction, not proof of the old stderr or evidence of a production reload
defect.

The sanitized serial log is retained locally on Games2 at
`vm/state/exec-reload-package-full-kvm-20261230-r1-deploy.serial` with SHA-256
`207fa6dd379c0221c2e338b9569f80391b8736c3b273c50258cc7a55e6750f51`. The
disposable QCOW2 image was removed after validation. VM images and package
archives remain outside the Git repository.
