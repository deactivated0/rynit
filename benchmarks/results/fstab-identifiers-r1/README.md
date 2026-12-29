# Artix native fstab swap identifiers

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Behavior verified

Native fstab generation now accepts swap sources by absolute path, `UUID=`,
and `LABEL=`. UUIDs map to `/dev/disk/by-uuid/`. Labels map to
`/dev/disk/by-label/`, with udev-style hex escaping for spaces and path
characters. When the loaded graph contains `devices.target`, the generated
local fstab target requires it and orders after it so identifier links exist
before swap activation.

The disposable Artix KVM test formatted one VirtIO block device as swap with
UUID `01234567-89ab-cdef-0123-456789abcdef` and label `rynit swap`. It verified
that both udev aliases resolved to `/dev/vdc`, confirmed `devices.target` and
`udev-coldplug.service` were active, and activated the same device through its
direct path, UUID, and label at priorities 30, 31, and 32. Each activation was
stopped before the next. Shutdown completed without forced cleanup, with a
read-only root and zero managed swaps or mounts remaining.

| Additional check | Result |
| --- | --- |
| Dinit recovery boot | Reached `DINIT_RECOVERY_READY`; QEMU exited cleanly. |
| Gaming lifecycle suite | Passed; clean shutdown and no managed mounts remaining. |
| General Rynit smoke suite | Passed; clean shutdown and no managed mounts remaining. |
| QCOW2 integrity | `qemu-img check` reported no errors. |

An initial KVM run showed that the alias was not available before udev coldplug
had completed. The graph now orders identifier-based fstab activation after
`devices.target`, and the passing fixture explicitly checks coldplug and
canonical alias resolution.

## Build and reproduction

The tested Rynit package is `rynit 0.1.0-31`; its SHA-256 is
`fc0e5fa25529fe1e701f69663ff5ec3d82957e9fa9a723e672186c90b5654c0c`. The
packaged image hash is
`d3377c3586585a6767eddeae670b40302a34fc805dabc057ed742d847c6b5a5f`. The
final fixture-refresh image hash is
`478e27529dde3f6e745328cf60752a60457b43ffb98ed380740c2000490199ff`.

From the repository root, the package build used this disposable Artix base:

```sh
python3 vm/lab.py --timeout 180 deploy --build-in-guest --with-extras artix \
  --base vm/state/artix.gaming-r2.qcow2 \
  --output vm/state/artix.fstab-identifiers-r5.qcow2 --linked
python3 vm/lab.py deploy --refresh-fixtures \
  --base vm/state/artix.fstab-identifiers-r5.qcow2 \
  --output vm/state/artix.fstab-identifiers-r6.qcow2 --linked
python3 vm/lab.py --timeout 120 test fstab \
  --image vm/state/artix.fstab-identifiers-r6.qcow2
python3 vm/lab.py --timeout 90 test dinit \
  --image vm/state/artix.fstab-identifiers-r5.qcow2
python3 vm/lab.py --timeout 120 test gaming \
  --image vm/state/artix.fstab-identifiers-r5.qcow2
python3 vm/lab.py --timeout 90 test smoke \
  --image vm/state/artix.fstab-identifiers-r5.qcow2
```

The final fstab serial trace and JSON report, plus the Dinit, gaming, and smoke
traces, are retained alongside this report. These are VM storage lifecycle
results; no physical storage, GPU, or gaming performance claim is made.
