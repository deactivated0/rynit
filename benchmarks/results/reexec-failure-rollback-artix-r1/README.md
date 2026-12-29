# PID 1 re-exec failure recovery: Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

A feature-gated Artix package build injected a missing replacement executable so the kernel `execve` call returned `ENOENT`. The existing manager returned an error to `rynctl`; the test client required the explicit `VM-injected execve failure:` detail, then issued additional manager requests and checked live state. The old PID 1 remained responsive, the same simple foreground service remained active with the same PID and `/proc` start time, and its post-failure log marker arrived once through `rynlog`.

| Check | Observed result |
| --- | --- |
| Injected replacement call | `execve` returned `ENOENT`; refusal returned to client |
| PID 1 process start time | 9 before and after |
| Service main PID | 218 before and after |
| Service process start time | 133 before and after |
| Post-failure service log marker | Exactly one, read through `rynlog` |
| Failure-scenario target ready | 12 ms |
| Failure-scenario shutdown | Not forced; root read-only; zero managed mounts |
| Failure-scenario QEMU status | 0 |
| Normal successful re-exec on same packages | Passed; target ready in 8 ms; orderly shutdown; QEMU status 0 |
| Dinit recovery on same package image | Console login in 4,596.6 ms; QEMU status 0 |

The failure test checks more than a nonzero command result: the VM client requires the manager's error to identify the test-injected `ENOENT`, queries the same service PID after the error, checks the process start time, verifies the target is active, signals the process, and reads exactly one new log marker. The Python parser independently rejects changed process identities, missing or duplicate log markers, forced shutdown, leftover managed mounts, or nonzero QEMU exit.

This verifies the rollback path when `execve` returns to the original process. It does not verify recovery if the new image successfully replaces PID 1 and then rejects its snapshot/configuration, or broader restore states involving notification, activation, sockets, mounts, and multiple active services.

## Configuration

- Artix Linux x86_64 guest, QEMU/KVM, 4 vCPUs, 4096 MiB RAM.
- Disposable linked QCOW2 overlay with QEMU snapshot-mode test boots and serial logging.
- The missing-executable fault injection exists only in the explicit `vm-reexec-test` feature build; standard packages continue to exec `/proc/self/exe`.
- Test packages are preserved in `package artifacts`. Raw deployment, failure, success, and Dinit JSON/serial outputs are in `raw/`.
- The overlay remained under `/tmp` and was not copied to the nearly full Games2 filesystem.
- Workspace tests, Clippy with `-D warnings`, `cargo fmt --check`, 48 VM harness tests, and shell syntax checks passed.
- No GPU test, GPU passthrough, or physical host boot test was performed.

## Reproduction

Build and install the fault-test packages inside the disposable Artix guest:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 1800 deploy \
  --build-in-guest --vm-reexec-test --linked \
  --base /tmp/rynit-lab-state/artix-reexec-live-r2.qcow2 \
  --output /tmp/rynit-lab-state/artix-reexec-failure-r2.qcow2
```

Run the injected failure, successful re-exec, and Dinit recovery scenarios:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 120 \
  test reexec-failure --image /tmp/rynit-lab-state/artix-reexec-failure-r2.qcow2

RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 120 \
  test reexec --image /tmp/rynit-lab-state/artix-reexec-failure-r2.qcow2

RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 120 \
  test dinit --image /tmp/rynit-lab-state/artix-reexec-failure-r2.qcow2
```

`SHA256SUMS` covers captured raw outputs and test packages. `SOURCE_SHA256SUMS` records the workspace sources and scripts used for the run.
