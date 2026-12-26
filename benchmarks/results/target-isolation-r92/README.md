# Artix target isolation validation

This is functional evidence for switching the active target graph and entering rescue or emergency targets. It is not a performance benchmark or a production readiness claim.

## Configuration

- Candidate: `vm/state/artix.target-isolation-r92.qcow2` (linked QCOW2)
- Base: `vm/state/artix.exec-start-post-r91.qcow2`
- Guest: Artix Linux x86_64, QEMU/KVM, 4 vCPUs and 4096 MiB
- Commands:
  - `python vm/lab.py --timeout 300 deploy --base vm/state/artix.exec-start-post-r91.qcow2 --output vm/state/artix.target-isolation-r92.qcow2 --linked`
  - `python vm/lab.py --timeout 300 test isolation --image vm/state/artix.target-isolation-r92.qcow2`
  - `python vm/lab.py --timeout 300 test smoke --image vm/state/artix.target-isolation-r92.qcow2`
  - `python vm/lab.py --timeout 300 test dinit --image vm/state/artix.target-isolation-r92.qcow2`
  - `cargo test --workspace`
  - `cargo run --quiet -p rynit --bin rynalyze -- verify --config services/system`
- Logs: `vm/state/artix.target-isolation-r92-isolation-{setup,test}.{serial,json}`

## Results

- The workspace suite passed, including 29 manager integration tests. Formatting checks passed.
- The source service graph validated 11 units and 11 ordering edges. The guest setup graph validated 130 units and 116 ordering edges.
- The Artix guest verified that isolation stops units outside the destination's `Requires=`/`Wants=` closure, keeps shared dependencies active, then starts the destination. It also exercised the `rescue` and `emergency` CLI aliases.
- The isolation guest reached `RYNIT_ISOLATION_TEST_COMPLETE`, then powered off with QEMU status 0. Shutdown was not forced; root was read-only and no managed mounts remained.
- The standard `smoke.target` boot passed and shut down cleanly: QEMU status 0, no forced shutdown, root read-only, and zero managed mounts remaining.
- Dinit recovery boot reached console login successfully (QEMU status 0).
- The setup guest is intentionally stopped by the harness after it observes the setup marker; the isolated test then boots from its disposable overlay.
- The recorded 68.0-second host-target interval includes host scheduling delay and is not a boot-time measurement.

## Artifacts and limitations

- QEMU report: `vm/state/artix.target-isolation-r92-isolation-test.json`
- Serial log: `vm/state/artix.target-isolation-r92-isolation-test.serial`
- This validates one target-isolation workload. It does not establish full recovery behavior under failed dependencies, concurrent management requests, or service shutdown timeouts.
- Broader failed-target recovery testing remains necessary before treating isolation as production complete.
