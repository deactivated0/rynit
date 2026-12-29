# Idle automount restoration across PID 1 re-exec

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Four independent Artix Linux x86_64 QEMU/KVM snapshot boots passed the idle automount re-exec test. Each boot started `auto-data.automount` while its backing mount was inactive, kept PID 1's start time unchanged across `rynctl daemon-reexec`, then accessed the trigger and verified the backing bind mount became active with the expected file. Every run shut down without force, remounted root read-only, left zero managed mounts, and exited QEMU with status 0.

The restored descriptor pair is checked before use: the event FD must be a nonblocking read-only pipe, and the control FD must be a directory on autofs whose unique mount ID matches the manager's saved storage identity. The manager accepts this case only when there is no handled autofs request or mount worker and the backing mount is inactive. Pending request tokens, active backing mounts, automount expiry workers, and broader storage handoff remain unsupported.

| Run | PID 1 identity | Trigger restored | Backing mount activated | Orderly shutdown | QEMU |
| --- | --- | --- | --- | --- | ---: |
| 1 | Preserved | Yes | Yes | Yes | 0 |
| 2 | Preserved | Yes | Yes | Yes | 0 |
| 3 | Preserved | Yes | Yes | Yes | 0 |
| 4 | Preserved | Yes | Yes | Yes | 0 |

These are functional tests, not boot or performance benchmarks. A separate Dinit recovery boot on the same image reached its marker at 10,229 ms and serial login at 11,274 ms (QEMU status 0).

## Build and image

The test-only `0.1.0-58` Artix packages were rebuilt inside the isolated Artix guest from the current source with `vm-reexec-test`; package checks passed. The first guest build layer was 2.8 GiB, so its saved package archives were replayed onto the existing linked Artix base. The resulting test image is 11 MiB (10.8 MiB allocated) and passes `qemu-img check`. Its backing image is `artix.reexec-socket-r1.qcow2`. Saved direct-kernel boot files are under `vm/state/installed`. This image is a test artifact, not a production release.

The raw directory contains all four test serial transcripts and JSON reports, the Dinit recovery trace, package build/export/replay traces, and reports. `SHA256SUMS` covers the raw evidence; `image.SHA256SUMS` covers the linked image and boot files. Test package archives and their hashes are in `packaging/artifacts/2026-12-14-reexec-automount-test-r1`.

## Reproduction

Run the four functional checks and Dinit recovery with the lab's default 4 vCPUs and 4 GiB guest memory:

```sh
python3 vm/lab.py --timeout 90 test reexec-automount \
  --image vm/state/artix.reexec-automount-r1.qcow2
python3 vm/lab.py --timeout 60 test dinit \
  --image vm/state/artix.reexec-automount-r1.qcow2
```

Recreate the linked image by replaying the saved test packages onto the prior test base:

```sh
python3 vm/lab.py deploy \
  --install-packages packaging/artifacts/2026-12-14-reexec-automount-test-r1 \
  --linked --base vm/state/artix.reexec-socket-r1.qcow2 \
  --output vm/state/artix.reexec-automount-r2.qcow2
```

No GPU test or GPU passthrough was run. The host init and boot configuration were not changed.
