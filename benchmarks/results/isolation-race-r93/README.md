# Artix target isolation concurrency validation

This report validates that direct and event-driven activation cannot bring an out-of-target unit back while target isolation is in progress. It is functional reliability evidence, not a performance benchmark.

## Configuration

- Candidate: `vm/state/artix.isolation-race-r93.qcow2` (linked QCOW2)
- Base: `vm/state/artix.target-isolation-r92.qcow2`
- Guest: Artix Linux x86_64 under QEMU/KVM, host CPU passthrough, 4 vCPUs, 4096 MiB
- Commands:
  - `cargo test --workspace`
  - `python vm/lab.py --timeout 300 deploy --base vm/state/artix.target-isolation-r92.qcow2 --output vm/state/artix.isolation-race-r93.qcow2 --linked`
  - `python vm/lab.py --timeout 300 test isolation --image vm/state/artix.isolation-race-r93.qcow2`
  - `python vm/lab.py --timeout 300 test smoke --image vm/state/artix.isolation-race-r93.qcow2`
  - `python vm/lab.py --timeout 300 test dinit --image vm/state/artix.isolation-race-r93.qcow2`

## Results

- Workspace tests passed: 61 library tests, 29 manager integration tests, 14 other crate/binary tests, and documentation tests.
- The manager regression holds isolation open during a 500 ms `ExecStopPost=`. A concurrent start request for an out-of-target unit is rejected, and the unit remains inactive after isolation completes.
- The manager's central activation path also ignores new activation requests for units outside the active isolation closure, covering socket, timer, and path activation routes that use it.
- Artix KVM isolation test passed: 130 units and 116 ordering edges validated during setup; the destination became ready, the former target and out-of-closure services stopped, and QEMU exited with status 0.
- Artix smoke boot passed and shut down without forced shutdown; root was read-only and no managed mounts remained.
- Dinit recovery boot reached console login with QEMU status 0.

## Artifacts and limits

- Candidate deployment: `vm/state/artix.isolation-race-r93-deploy.{serial,json}`
- Isolation: `vm/state/artix.isolation-race-r93-isolation-{setup,test}.{serial,json}`
- Smoke: `vm/state/artix.isolation-race-r93-smoke-test.{serial,json}`
- Dinit recovery: `vm/state/artix.isolation-race-r93-dinit-test.{serial,json}`
- This covers an explicit concurrent start and central activation gating. It does not yet inject real concurrent socket, timer, or path events into a system-manager isolation transition, nor does it validate isolation when the destination graph has failed dependencies.
- PID 1 stateful re-execution remains unimplemented.
