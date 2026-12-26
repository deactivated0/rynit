# Artix `ExecStopPost=` lifecycle validation

This run verifies ordered `ExecStopPost=` execution, cgroup placement, error reporting, bounded timeout handling, shutdown, and the retained Dinit recovery path. It is a functional validation, not a comparative performance benchmark.

## Configuration

- Candidate: `vm/state/artix.exec-stop-post-r89.qcow2` (12,124,160 bytes, linked QCOW2)
- Base: `vm/state/artix.exec-stop-post-r88.qcow2`
- Architecture: Artix Linux x86_64 guest under QEMU/KVM, 4 vCPUs, 4096 MiB
- Commands:
  - `python vm/lab.py --timeout 300 deploy --base vm/state/artix.exec-stop-post-r88.qcow2 --output vm/state/artix.exec-stop-post-r89.qcow2 --linked`
  - `python vm/lab.py --timeout 300 test smoke --image vm/state/artix.exec-stop-post-r89.qcow2`
  - `python vm/lab.py --timeout 300 test dinit --image vm/state/artix.exec-stop-post-r89.qcow2`
- Smoke serial log: `vm/state/artix.exec-stop-post-r89-smoke-test.serial`
- Dinit serial log: `vm/state/artix.exec-stop-post-r89-dinit-test.serial`

## Results

- Rust workspace: `cargo test --workspace` passed (60 library tests, 27 manager integration tests, 5 migration tests, plus compatibility, gaming, binary and documentation targets).
- Formatting: `cargo fmt --all -- --check` passed.
- Guest script syntax: `bash -n vm/guest-smoke.sh` passed.
- Artix smoke: passed, QEMU exit status 0; `RYNIT_EXEC_STOP_POST_VERIFIED` appeared in serial output. The serial log records `main`, `post-1`, `post-2` in order. Guest assertions checked distinct per-hook cgroup paths, hook failure, and stop deadline expiry.
- Clean shutdown: `shutdown_forced=false`, `shutdown_root_read_only=true`, `managed_mounts_remaining=0`, kernel poweroff at 27,176.1 ms from test start.
- Dinit recovery boot: passed, QEMU exit status 0.
- Rynit smoke target readiness: 4,427 ms from manager entry; this is one functional run, not a boot performance claim.

## Artifacts

- Smoke report: `vm/state/artix.exec-stop-post-r89-smoke-test.json`
- Dinit report: `vm/state/artix.exec-stop-post-r89-dinit-test.json`
- Linked candidate retains the base image as its backing file; keep both images together to boot it.

