# ExecStartPre Artix validation

## Scope

Verify ordered pre-start execution, cgroup continuity, failure and timeout handling, stop cancellation, and the preserved Dinit recovery entry on a packaged Artix guest.

## Configuration

- Candidate image: `vm/state/artix.exec-start-pre-r84.qcow2`
- Base image: `vm/state/artix.exec-start-pre-debug-r83.qcow2`
- Guest: Artix Linux x86_64 under QEMU/KVM, with Rynit selected for the smoke run and a separate GRUB Dinit recovery entry
- Candidate package set: Rynit `0.1.0-37`, Artix integration `0.1.0-14`, and matching tools, services, compatibility, gaming, and migration packages
- Tests: `python vm/lab.py --timeout 240 test smoke|dinit --image vm/state/artix.exec-start-pre-r84.qcow2`

## Results

- The Rynit smoke run emitted `RYNIT_EXEC_START_PRE_VERIFIED`. Two pre-start commands ran in order before `ExecStart=`. All three recorded `/proc/self/cgroup` as `0::/rynit/lab-start-pre.service`.
- A failing pre-start command reported exit status 1 and prevented `ExecStart=`. A 100 ms startup deadline stopped a sleeping pre-start command and also prevented `ExecStart=`. Stopping a running pre-start command returned the unit to inactive without running the main command.
- The smoke target reached ready at 2899 ms. The runner reported orderly root read-only shutdown, zero managed mounts remaining, QEMU status 0, and no error.
- The separate Dinit recovery entry reached its console login marker; QEMU status was 0 with no runner error.
- The full workspace suite passed: 60 core tests, 26 manager integration tests, 4 migration tests, and all compatibility, gaming, binary, and documentation test targets. `cargo fmt --all -- --check` and `bash -n vm/guest-smoke.sh` also passed.

Artifacts: `vm/state/artix.exec-start-pre-r84-{smoke-test,dinit-test}.{json,serial}`. These are functional checks and establish no performance improvement.
