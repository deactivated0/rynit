# Socket activation across PID 1 re-exec

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Four independent Artix Linux x86_64 QEMU/KVM boots verified a stable native Unix stream listener across successful same-PID `rynctl daemon-reexec`. The inherited listener descriptor was checked against the compiled socket type, address, blocking flags, and bound-path device/inode and permissions before it was restored. The listener remained active, and a client connected after re-exec; the socket-activated service returned the expected response in every run. The fourth run repeated the documented test command using only the saved image and boot files, with no temporary build-state override.

The test-only `0.1.0-58` core packages were rebuilt inside an Artix guest from the current source with the `vm-reexec-test` feature. Package checks passed. The packages were installed on the saved Artix image without refreshing its package base, keeping the durable linked layer small.

| Run | PID 1 init | Target ready | PID 1 identity | Socket reply | Shutdown | QEMU |
| --- | ---: | ---: | --- | --- | --- | ---: |
| 1 | 904 ms | 952 ms | Preserved | Received | Non-forced, root read-only, 0 managed mounts | 0 |
| 2 | 828 ms | 875 ms | Preserved | Received | Non-forced, root read-only, 0 managed mounts | 0 |
| 3 | 927 ms | 985 ms | Preserved | Received | Non-forced, root read-only, 0 managed mounts | 0 |
| 4 | 871 ms | 919 ms | Preserved | Received | Non-forced, root read-only, 0 managed mounts | 0 |

These timings include the functional test setup and are not boot benchmarks. Dinit recovery on the same linked image reached its recovery marker at 9,956 ms and serial login at 10,994 ms; QEMU exited 0.

## Image and evidence

The durable Artix test image is an 11.1 MiB linked QCOW2 layer (10.8 MiB allocated), backed by `artix.reexec-path-r1.qcow2`. Its QCOW2 check passed. The saved kernel and initramfs are required to repeat the direct-kernel test. `image.SHA256SUMS` covers the image and boot files. Test-only package archives are in `packaging/artifacts/2026-12-14-reexec-socket-test-r1`.

`raw/` contains all four serial transcripts and JSON reports, the Dinit recovery transcript, the guest package-build transcript and report, the package export transcript and report, and the package-replay deployment transcript and report. `SHA256SUMS` covers those files.

No GPU test or passthrough was run. This milestone covers a stable `Accept=no` Unix stream listener with no queued accepted connections. It does not validate `Accept=yes` queues, datagram listeners, automounts, mounted storage, or a complete desktop service set across re-exec.

## Reproduction

Run the saved image with the lab's default 4 vCPUs and 4 GiB guest memory:

```sh
python3 vm/lab.py --timeout 60 --memory 4096 --cpus 4 test reexec-socket \
  --image vm/state/artix.reexec-socket-r1.qcow2
python3 vm/lab.py --timeout 60 --memory 4096 --cpus 4 test dinit \
  --image vm/state/artix.reexec-socket-r1.qcow2
```

Recreate a linked image by installing the saved test packages on the saved Artix base:

```sh
python3 vm/lab.py --timeout 60 --memory 4096 --cpus 4 deploy \
  --install-packages packaging/artifacts/2026-12-14-reexec-socket-test-r1 \
  --linked --base vm/state/artix.reexec-path-r1.qcow2 \
  --output vm/state/artix.reexec-socket-r2.qcow2
python3 vm/lab.py --timeout 60 --memory 4096 --cpus 4 test reexec-socket \
  --image vm/state/artix.reexec-socket-r2.qcow2
```
