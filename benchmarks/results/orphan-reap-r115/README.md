# PID 1 orphan adoption and reaping

The packaged Artix PID 1 passed a direct adoption and reaping check in a disposable KVM guest. A oneshot service spawned a detached child, moved that child out of the service cgroup so normal service cleanup could not terminate it, then exited. The guest asserted that the living child's `/proc/PID/status` reported `PPid: 1`, released it, observed its explicit clean-exit marker, and waited until `/proc/PID` disappeared. The disappearance after the clean-exit marker confirms PID 1 reaped the adopted process rather than leaving a zombie. The default target remained active and the full smoke suite powered off cleanly with the root filesystem read-only and no managed mounts remaining.

The same fixture-updated image booted into the preserved Dinit recovery environment and reached the explicit recovery marker. The QCOW2 overlay passed `qemu-img check`; it is 4.45 MiB and retains its backing chain under `$RYNIT_STORAGE`.

```sh
python vm/lab.py deploy --refresh-fixtures --linked \
  --base vm/state/artix.orphan-reaper-r114.qcow2 \
  --output vm/state/artix.orphan-reaper-r115.qcow2
python vm/lab.py --timeout 120 test smoke \
  --image vm/state/artix.orphan-reaper-r115.qcow2
python vm/lab.py --timeout 65 test dinit \
  --image vm/state/artix.orphan-reaper-r115.qcow2
```

The final passing image is `vm/state/artix.orphan-reaper-r115.qcow2` (SHA-256 `91f3db2f54d7d98afbfdb8b796cc5a1072ec21a5f2476d0dd838db5ce2bcc919`). Attempts r112–r114 are retained as harness development failures: they exposed cgroup cleanup, a reparenting observation race, and the need to stop a completed oneshot unit before removing its definition. They are not counted as passing runs. The successful raw logs are smoke and Dinit recovery; the failed iteration logs are preserved alongside them.
