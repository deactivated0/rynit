# Managed LUKS volumes in Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The r28 package unlocked a real LUKS2 volume on a disposable 96 MiB VirtIO
disk. PID 1 used a compiled graph that included both `/etc/crypttab` and
`/etc/fstab`. The Artix udev coldplug unit provided the readiness boundary
for device aliases and mapper events. The fixture used an ephemeral random
key and a short KDF setting to keep the test quick. [Configuration guide](../../../docs/encrypted-storage.md) · Guest setup trace · Guest test trace

| Guest case | Verified result |
| --- | --- |
| Boot with encrypted ext4 | The fstab mount requested its `noauto` LUKS mapping by dependency. The boot fixture read data from the mounted volume. The missing optional mapping failed and the target still reached readiness. |
| Stop and restart | Stopping the required mapping unmounted its consumer before closing it. Restarting the mount reopened the volume and recovered the marker written before the stop. |
| Key and ownership checks | A wrong key and a group-readable key failed. Rynit preserved a mapping opened manually before its own start request. The read-only option exposed a read-only block device. |
| Failure after creation | The fixture caused cryptsetup to report a failure after creating a real mapping. Rynit cleaned up the device without a second management request. |
| Invalid reload | A malformed crypttab invalidated the compiled cache. The candidate text graph was rejected, and the active filesystem remained usable. |
| Shutdown | The guest reached kernel poweroff with a read-only root and zero remaining managed LUKS mappings, swap areas and mounts. |

The packaged smoke, native fstab, automount and Dinit recovery tests also
passed. Privileged operations were confined to disposable guest disks.
Smoke · fstab · Automount · Dinit recovery

The initial provisioning run timed out after package installation. Leaving
DHCP teardown to the guest shutdown and starting udev during provisioning
allowed the scratch device to be prepared. The subsequent r27 boot timed
out waiting for cryptsetup during normal startup. The r28 graph orders
encrypted storage after Artix udev coldplug and retains udev through close.
Early r28 fixture attempts also exposed an exclusive-open check when a test
tried two mappings of the same device, and an assertion that read device
state before asynchronous cleanup finished. The corrected fixture closes
each mapping before opening the next, and observes the terminal failed state
before checking the kernel device. First provisioning attempt · Prototype boot · Exclusive-open trace · Cleanup assertion trace

```sh
vm/lab.py --timeout 90 deploy --build-in-guest --linked \
  --base vm/state/artix.luks-r27.qcow2 --output vm/state/artix.luks-r28.qcow2
vm/lab.py --timeout 120 test luks --image vm/state/artix.luks-r28.qcow2
vm/lab.py test smoke --image vm/state/artix.luks-r28.qcow2
vm/lab.py test dinit --image vm/state/artix.luks-r28.qcow2
vm/lab.py test fstab --image vm/state/artix.luks-r28.qcow2
vm/lab.py test automount --image vm/state/artix.luks-r28.qcow2
```

## Default console boot

All 30 paired boots reached the identical console workload on the same Artix
disk, kernel and initramfs. Neither build loaded crypttab or used a managed
encrypted volume. The runner alternated order. It labels the staged r26
manager `candidate` and the installed r28 manager `reference`. The table
reports r28 minus r26. Host file caches and background activity were
uncontrolled. All samples · Full statistics · [Distribution](boot-regression/distribution.svg) · Configuration and image hashes · Executable hashes

| Metric | r26 median | r28 median | Median paired difference | 95% median rank interval |
| --- | ---: | ---: | ---: | ---: |
| Manager handoff to workload readiness | 32.30 ms | 35.61 ms | +2.32 ms | −1.47 to +5.78 ms |
| QEMU launch to serial login | 2,342.81 ms | 2,349.83 ms | +10.19 ms | −4.81 to +17.20 ms |
| PID 1 RSS | 3,004 KiB | 3,036 KiB | +32 KiB | +24 to +32 KiB |
| PID 1 PSS | 1,577.5 KiB | 1,609 KiB | +30 KiB | +28 to +32 KiB |
| PID 1 read calls at readiness | 2,279 | 2,279 | 0 | 0 to +1 |

Both readiness intervals cross zero. The packaged manager grew from
1,086,440 to 1,115,112 bytes. The encrypted guest fixture verifies lifecycle
behavior. Its KDF and workload are specific to the test and do not establish
unlocking performance on a desktop volume.

```sh
vm/lab.py --timeout 90 deploy --refresh-fixtures --compare-guest --linked \
  --base vm/state/artix.luks-r28.qcow2 --output vm/state/artix.compare-luks-r28.qcow2 \
  --compare-candidate vm/state/packages/artix.namespace-r26/rynit-0.1.0-26-x86_64.pkg.tar.zst
python3 benchmarks/compare.py --builds --pairs 30 --image vm/state/artix.compare-luks-r28.qcow2
```
