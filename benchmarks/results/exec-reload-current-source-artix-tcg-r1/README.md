# Current-source ExecReload Artix TCG validation

## Result

- Rynit source: commit `4e30731` (the Artix run used the identical working
  tree change before it was committed).
- Guest: Artix Linux x86_64, based on the retained current-source package
  validation image; QEMU 11.1.3 using multi-threaded TCG, 4 vCPUs, and 4096
  MiB RAM.
- The guest built the current source and ran
  `exec_reload_reports_failure_and_enforces_the_service_deadline`: **1
  passed, 0 failed**, with the current 500 ms non-timeout fixture deadline.
- The manager-test build compiled and installed `rynalyze`; the deployment's
  `rynalyze verify` then returned successfully, and the harness emitted
  `RYNIT_DEPLOY_COMPLETE`.
- QEMU exited 0. `qemu-img check` reported no image errors.

This is a functional TCG test. It provides no competitive timing result and
does not identify the missing stderr from the original historical failure.
That stderr remains absent from the retained original trace.

## Harness correction

The first fresh-base attempt ran the manager test successfully, then failed
afterwards because the manager-test-only build did not install `rynalyze`,
which the deployment script unconditionally uses for unit-graph verification.
The manager-test branch now builds and installs `rynalyze`. The follow-up
Artix run above completed the verification and deployment stages. The VM
harness suite passed 27 tests after this change, and shell syntax checks
passed.

## Limits and artifacts

The deployment could not remount its root filesystem read-only while build
artifacts and generated units were present; it emitted
`RYNIT_DEPLOY_ROOT_SYNCED_RW` and then powered off. This run does not claim a
Rynit PID 1 boot, service shutdown validation, Dinit recovery, desktop
readiness, or a clean read-only-root shutdown. KVM remains inaccessible to
this account, and no GPU or gaming test was run.

The base image, linked test image, serial log, build cache, and temporary
files stayed on Games2. The retained result image is
`/mnt/Games2/rynit/vm/state/rynit-current-execreload-tcg-20261230-r2.qcow2`;
the serial log is
`/mnt/Games2/rynit/vm/state/rynit-current-execreload-tcg-20261230-r2-deploy.serial`.

| Artifact | SHA-256 |
|---|---|
| Linked QCOW2 image | `670df20f17386e340aa6ea4db205b82e1a95d9e3a082b0a7556c4039399c9f3a` |
| Serial log | `7f3cb937859b00c1ae086fdd72e41f2e70306a084ab63001bb3eaf856bb8dccf` |

## Reproduction

From the repository root, with the Games2-local QEMU bundle present:

```sh
RYNIT_LAB_ACCEL=tcg TMPDIR=/mnt/Games2/rynit/vm/state/tmp \
python3 vm/lab.py --timeout 3600 deploy --build-in-guest --linked \
  --manager-test exec_reload_reports_failure_and_enforces_the_service_deadline \
  --base /mnt/Games2/rynit/vm/state/artix-current-source-package-validation-20261230-r1.qcow2 \
  --output /mnt/Games2/rynit/vm/state/rynit-current-execreload-tcg-20261230-r2.qcow2
```
