# Live simple-service PID 1 re-exec: Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

A feature-gated Artix guest ran `rynctl daemon-reexec` with one stable foreground `Type=simple` service active in three independent QEMU starts. Each replacement manager reported success only after restoring the active target, original service PID, pidfd-backed process identity, cgroup state where present, and stdout/stderr log readers.

| Check | Observed result |
| --- | --- |
| PID 1 process start time | 10 before and after |
| Service main PID | 221 before and after |
| Service process start time | 150 before and after |
| Post-re-exec service log marker | Exactly one, read through `rynlog` |
| Manager init / target ready | 13 ms / 13 ms |
| Target ready across three runs | 13 ms, 14 ms, 15 ms |
| Shutdown | Not forced; root read-only; zero managed mounts |
| Re-exec test QEMU status | 0 |
| Dinit recovery console login | 6,146.9 ms; QEMU status 0 |

The test service writes a marker before re-exec and handles `SIGUSR1` by writing a second marker afterward. The test client records the service PID and `/proc` start time around re-exec, signals the same service process after identity checks, and reads the log through `rynlog`. All three runs preserved both identities and received the marker exactly once. The Python harness rejects changed PID/start time, duplicate/missing log marker, failed target restoration, forced shutdown, leftover managed mounts, or nonzero QEMU status. Raw serial logs and JSON summaries for all three runs are in `raw/`.

This is functional evidence for one foreground simple service and its log pipes. It does not validate re-exec with notification/forking services, activation sources, sockets, mounts, adaptive pressure readers, a full Artix desktop, or replacement-image rollback. The 13 ms figure is target readiness in this test guest; it is not a comparative boot result. The Dinit login time is a recovery check, not a benchmark comparison.

## Configuration

- Artix Linux x86_64 guest, QEMU/KVM, 4 vCPUs, 4096 MiB RAM.
- Disposable linked QCOW2 overlay, serial console, 120 s scenario timeout; three separate test boots used the same unchanged overlay with QEMU snapshot mode.
- Test-only feature: `vm-reexec-test`. The corresponding unit and test client are excluded from normal package builds.
- Rynit, service, and tools package archives are preserved in `test packages`.
- The 786 MiB allocated QCOW2 overlay remained under `/tmp`; it was not copied to the nearly full Games2 filesystem. Rebuild from the current Artix/Dinit base with `vm/lab.py` if the scratch image has been removed.
- Rust workspace tests with `--features rynit/vm-reexec-test`, Clippy with `-D warnings`, `cargo fmt --check`, 47 VM harness tests, and shell syntax checks passed.
- No GPU test, GPU passthrough, or physical host boot test was performed.

## Reproduction

Build and deploy the feature-gated package set inside the Artix guest, using the preceding linked image as the base:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 1800 deploy \
  --build-in-guest --vm-reexec-test --linked \
  --base /tmp/rynit-lab-state/artix-reexec-live-r1.qcow2 \
  --output /tmp/rynit-lab-state/artix-reexec-live-r2.qcow2
```

Run re-exec and Dinit recovery on the resulting image:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 120 \
  test reexec --image /tmp/rynit-lab-state/artix-reexec-live-r2.qcow2

RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 120 \
  test dinit --image /tmp/rynit-lab-state/artix-reexec-live-r2.qcow2
```

`SHA256SUMS` covers the captured raw outputs. `SOURCE_SHA256SUMS` records the implementation, test harness, unit definitions, and package recipe used for this run.
