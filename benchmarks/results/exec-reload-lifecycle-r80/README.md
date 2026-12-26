# ExecReload lifecycle and no-block validation

## Scope

Verify that `rynctl --no-block reload UNIT` queues an `ExecReload=` hook, that a second hook cannot overlap it, and that normal service operation and the Dinit recovery entry remain available.

## Configuration

- Candidate image: `vm/state/artix.exec-reload-r80.qcow2`
- Base image: `vm/state/artix.exec-reload-r79.qcow2`
- Guest: Artix Linux x86_64 under the repository's QEMU/KVM lab runner
- Storage: linked QCOW2 overlay in `$RYNIT_WORKSPACE/vm/state`
- Tests: `reload`, `smoke`, and `dinit` targets through `vm/lab.py`

## Results

- The guest reload script emitted both `RYNIT_RELOAD_NO_BLOCK_TEST_COMPLETE` and `RYNIT_RELOAD_TEST_COMPLETE`. It verified the queued hook, rejection of an overlapping synchronous reload, and preservation of the service main PID.
- Reload target readiness was 4234 ms; the test completed and QEMU powered off with status 0 and no runner error.
- Smoke target readiness was 2921 ms; root was read-only at shutdown, and QEMU exited with status 0.
- The GRUB Dinit recovery entry reached its console login marker; QEMU exited with status 0.
- The full Rust workspace suite passed: 59 core tests, 25 manager integration tests, and all compatibility, gaming, migration, binary, and documentation test targets.

The VM test artifacts are `vm/state/artix.exec-reload-r80-{reload-test,smoke-test,dinit-test}.{json,serial}`. No performance claim is made from these functional checks.
