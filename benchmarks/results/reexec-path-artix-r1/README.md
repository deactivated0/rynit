# Live path watches across PID 1 re-exec

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Four independent Artix Linux x86_64 QEMU/KVM boots verified that live inotify path watches survive successful same-PID `rynctl daemon-reexec` on the saved linked image. The feature-gated `0.1.0-58` packages were built inside an Artix guest from current source, then replayed onto the saved Artix base without refreshing the guest system. Tests used 4 vCPUs, 4 GiB RAM, the host CPU model, and the lab's VirtIO storage and network devices.

Before re-exec, the test target starts four active `.path` units. After re-exec, its tracked client verifies PID 1's `/proc/1/stat` start time is unchanged, confirms all four units remain active, then creates the triggering files. `PathExists`, `PathModified`, `PathExistsGlob`, and `DirectoryNotEmpty` each activate their separate oneshot service. All four runs observed every trigger, then shut down without force, with a read-only root, zero managed mounts, and QEMU status 0.

| Run | PID 1 init | Target ready | All watches fired | Shutdown | QEMU |
| --- | ---: | ---: | --- | --- | ---: |
| 1 | 329 ms | 541 ms | Yes | Non-forced, root read-only, 0 managed mounts | 0 |
| 2 | 34 ms | 65 ms | Yes | Non-forced, root read-only, 0 managed mounts | 0 |
| 3 | 341 ms | 742 ms | Yes | Non-forced, root read-only, 0 managed mounts | 0 |
| 4 | 341 ms | 763 ms | Yes | Non-forced, root read-only, 0 managed mounts | 0 |

These are functional-test timings, not boot benchmarks. Dinit recovery on the saved image reached the serial login prompt at 9,971 ms and QEMU exited 0.

## Image and storage

The durable image is artix.reexec-path-r1.qcow2, a 10.8 MiB linked QCOW2 file (10.6 MiB allocated) backed by `artix.reexec-calendar-r3.qcow2`. `qemu-img check` passed. The checksum is in `image.SHA256SUMS`.

The initial guest build refreshed the Artix package base and produced a 2.71 GiB layer. Games2 had 736 MiB free at the start, so that layer could not be stored there. The source base remained untouched. The packages from that guest build were replayed onto the saved base, producing the small durable image above; its four path-watch runs and Dinit recovery all passed. The test-only package archives are preserved in `packaging/artifacts/2026-12-14-reexec-path-test-r1`.

Raw guest-build, package-deployment, path-test, and Dinit traces are in `raw/`. `SHA256SUMS` covers those files. No GPU test or passthrough was run.

## Reproduction

To test the saved image:

```sh
python3 vm/lab.py --timeout 45 --memory 4096 --cpus 4 test reexec-path \
  --image vm/state/artix.reexec-path-r1.qcow2
python3 vm/lab.py --timeout 45 --memory 4096 --cpus 4 test dinit \
  --image vm/state/artix.reexec-path-r1.qcow2
```

To recreate a linked image from the saved test packages while keeping transient VM files in `/tmp`:

```sh
export RYNIT_LAB_STATE=/tmp/rynit-path-state
mkdir -p "$RYNIT_LAB_STATE"
ln -s $RYNIT_WORKSPACE/vm/state/vendor "$RYNIT_LAB_STATE/vendor"
python3 vm/lab.py --timeout 45 --memory 4096 --cpus 4 deploy \
  --install-packages packaging/artifacts/2026-12-14-reexec-path-test-r1 \
  --linked --base vm/state/artix.reexec-calendar-r3.qcow2 \
  --output vm/state/artix.reexec-path-r2.qcow2
python3 vm/lab.py --timeout 45 --memory 4096 --cpus 4 test reexec-path \
  --image vm/state/artix.reexec-path-r2.qcow2
python3 vm/lab.py --timeout 45 --memory 4096 --cpus 4 test dinit \
  --image vm/state/artix.reexec-path-r2.qcow2
```
