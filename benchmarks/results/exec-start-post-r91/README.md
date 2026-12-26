# Artix `ExecStartPost=` lifecycle validation

This is functional evidence for readiness gating, hook ordering, cgroup membership, failure, timeout, cancellation, normal shutdown and Dinit recovery. It is not a competitive performance benchmark.

## Configuration

- Candidate: `vm/state/artix.exec-start-post-r91.qcow2` (11,796,480 bytes, linked QCOW2)
- Base: `vm/state/artix.exec-start-post-r90.qcow2`
- Guest: Artix Linux x86_64, QEMU/KVM, 4 vCPUs and 4096 MiB
- Commands:
  - `python vm/lab.py --timeout 300 deploy --base vm/state/artix.exec-start-post-r90.qcow2 --output vm/state/artix.exec-start-post-r91.qcow2 --linked`
  - `python vm/lab.py --timeout 300 test smoke --image vm/state/artix.exec-start-post-r91.qcow2`
  - `python vm/lab.py --timeout 300 test dinit --image vm/state/artix.exec-start-post-r91.qcow2`
- Logs: `vm/state/artix.exec-start-post-r91-{smoke-test,dinit-test}.{serial,json}`

## Results

- Workspace: `cargo test --workspace` passed: 61 library tests, 28 manager integration tests, 6 migration tests, and all compatibility, gaming, binary and documentation targets.
- `cargo fmt --all -- --check` and `bash -n vm/guest-smoke.sh` passed.
- Smoke guest: passed, QEMU exit status 0. Serial output contains `RYNIT_EXEC_START_POST_VERIFIED`; guest assertions exercised ordered commands, service cgroup placement, failure, timeout, and cancellation before readiness.
- Stop hooks also passed in the same smoke run (`RYNIT_EXEC_STOP_POST_VERIFIED`).
- Dinit recovery boot: passed, QEMU exit status 0.
- Clean poweroff: `shutdown_forced=false`, `shutdown_root_read_only=true`, `managed_mounts_remaining=0`.
- This particular smoke run reached `smoke.target` in 19,271 ms from manager entry. The run experienced host-side delay and is not a boot-time performance measurement.

## Artifacts

- Smoke report: `vm/state/artix.exec-start-post-r91-smoke-test.json`
- Dinit report: `vm/state/artix.exec-start-post-r91-dinit-test.json`
- The candidate uses the r90 image as its backing file; retain both to boot it.

