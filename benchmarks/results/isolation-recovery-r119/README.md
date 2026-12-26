# Artix target isolation event and failure recovery (r119)

This is functional Artix KVM evidence, not a performance result or production readiness claim.

## Configuration

- Guest: Artix Linux x86_64, QEMU/KVM, based on `vm/state/artix.shutdown-interrupt-r116.qcow2`
- Disposable overlay for the isolation test; base image SHA-256: `6d3bc1c5d7da099f7fdba0f5e7d370c6d09e5f965252164bb82b458818563dbe`
- Commands:
  - `python vm/lab.py --timeout 90 test isolation --image vm/state/artix.shutdown-interrupt-r116.qcow2`
  - `python vm/lab.py --timeout 90 test smoke --image vm/state/artix.shutdown-interrupt-r116.qcow2`
  - `python vm/lab.py --timeout 90 test dinit --image vm/state/artix.shutdown-interrupt-r116.qcow2`
- Raw serial logs: `vm/state/artix.shutdown-interrupt-r116-isolation-{setup,test}.serial`, `vm/state/artix.shutdown-interrupt-r116-smoke-test.serial`, and `vm/state/artix.shutdown-interrupt-r116-dinit-test.serial`.

## Results

- During target isolation, an `ExecStopPost` hook held the transition open while a matching path event was injected. The path-triggered service stayed outside the destination dependency closure and did not start.
- Isolation into a target requiring a deliberately failing oneshot returned failure. The failing service and destination target reported failed; the manager remained responsive and reported degraded.
- A subsequent isolation into a recovery target succeeded, its readiness marker appeared, and manager state returned to running after clearing failed state.
- Isolation test reached `RYNIT_ISOLATION_RECOVERY_VERIFIED` and `RYNIT_ISOLATION_TEST_COMPLETE`; QEMU exited 0 after orderly shutdown. Root was read-only, shutdown was not forced, and no managed mounts remained.
- An initial smoke attempt exposed a fixture issue: the ExecStartPost cancellation hook spawned a child `sleep` process, which could outlive the tracked shell and delay cgroup cleanup. The hook now replaces the shell with `sleep` using `exec`. The focused manager test and full workspace suite passed, then the Artix smoke test passed with QEMU status 0, orderly shutdown, root read-only, and no managed mounts.
- Dinit recovery reached serial console login and exited QEMU 0.

## Limitations

This verifies the tested target graph and event timing only. It does not validate safe PID 1 re-execution, broader kernel behavior, or production readiness.
