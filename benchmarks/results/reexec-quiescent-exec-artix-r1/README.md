# Successful quiescent PID 1 re-exec: Artix KVM

## Result

The feature-gated QEMU test built and installed the current split Artix packages in a disposable linked image and exercised the same-PID `daemon-reexec` path. The serial guest reported `RYNIT_REEXEC_SUCCESS pid1=1 starttime_before=8 starttime_after=8`, followed by `RYNIT_REEXEC_TEST_COMPLETE`. QEMU exited with status 0. PID 1 then completed orderly shutdown: no forced termination, root read-only, and zero managed mounts.

The target was intentionally empty (`reexec-empty.target`), so this validates only the supported quiescent restore subset. It does not prove active-service continuity or full desktop re-exec. A separate boot of the same image through Dinit reached its serial login and exited QEMU with status 0.

## Configuration

- Artix x86_64 guest, KVM, 4 vCPUs, 4096 MiB memory.
- Disposable QCOW2 overlay based on the existing Artix Rynit/Dinit recovery image.
- QEMU serial console and exit status captured by `vm/lab.py`.
- The image stayed under `/tmp`; no multi-gigabyte image was copied to the nearly full Games2 filesystem.
- Test-only package archives, serial logs, JSON summaries and checksums are kept here and under `packaging/artifacts/2026-12-14-reexec-exec-test-r1/`.

## Reproduction

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 90 \
  test reexec --image /tmp/rynit-lab-state/artix-reexec-success-test-r2.qcow2
RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 90 \
  test dinit --image /tmp/rynit-lab-state/artix-reexec-success-test-r2.qcow2
```

The deploy run used `deploy --build-in-guest --vm-reexec-test --linked`; the test feature requires an explicit marker and is excluded from ordinary package builds. SHA256 manifests cover raw run evidence, package archives, and relevant source files. No GPU test or passthrough was performed.
