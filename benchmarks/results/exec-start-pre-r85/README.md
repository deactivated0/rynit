# ExecStartPre total-deadline validation

## Scope

Verify that the startup deadline covers the complete `ExecStartPre=` sequence and the main service command, with packaged Artix execution and recovery.

## Configuration

- Candidate image: `vm/state/artix.exec-start-pre-r85.qcow2`
- Base image: `vm/state/artix.exec-start-pre-r84.qcow2`
- Guest: Artix Linux x86_64 under QEMU/KVM; Dinit recovery entry retained
- Added deadline case: a 100 ms pre-start command followed by a 100 ms oneshot main command, under `TimeoutStartSec=150ms`
- Tests: `python vm/lab.py --timeout 240 test smoke|dinit --image vm/state/artix.exec-start-pre-r85.qcow2`

## Results

- Artix smoke emitted `RYNIT_EXEC_START_PRE_VERIFIED`; it checked ordered hooks, shared system service cgroup identity, failure, an individual startup timeout, the combined 150 ms deadline, and stop cancellation.
- The guest reported startup timeout for both the sleeping pre-start case and the combined pre-start/main case. QEMU reached clean, read-only-root shutdown with status 0 and no runner error.
- Dinit recovery reached its console login marker; QEMU status was 0 with no runner error.
- `cargo fmt --all -- --check`, `bash -n vm/guest-smoke.sh`, and `cargo test --workspace` passed. Totals: 60 core tests, 26 manager integration tests, 4 migration tests, plus all compatibility, gaming, binary, and doc-test targets.

Artifacts: `vm/state/artix.exec-start-pre-r85-{smoke-test,dinit-test}.{json,serial}`. These are functional checks and establish no performance improvement.
