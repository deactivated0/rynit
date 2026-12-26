# Managed ZRAM on Artix KVM

Rynit 0.1.0-19 loaded the stock Artix kernel's ZRAM driver, initialized a 256 MiB device and enabled it at swap priority 100. The active compressor was the kernel default, zstd on this image. The guest's pageout probe observed 16,384 KiB swapped while ZRAM was the only active swap device and verified every byte of its 16 MiB buffer on page-in. The test then stopped and reset the device, confirmed that Rynit refused an already-initialized device without changing its configured size, restarted the managed unit and shut down with no managed swap areas remaining. Guest trace

The first integration run reached successful activation and reset. Its fixture failed when the distribution's `zramctl` waited for udev initialization while attempting to set up the foreign device. The subsequent fixture used the kernel's sysfs size and reset controls for that independent setup. Native fstab swap and Dinit recovery passed on the same package image. Initial trace · Native fstab · Dinit recovery

This workload verifies data integrity and lifecycle for a bounded pageout. Sustained memory pressure and timing or compression comparisons remain unverified.

```sh
vm/lab.py --timeout 240 deploy --build-in-guest --linked \
  --base vm/state/artix.swap-r18-verified.qcow2 --output vm/state/artix.zram-r19.qcow2
vm/lab.py --timeout 90 test zram --image vm/state/artix.zram-r19.qcow2
vm/lab.py --timeout 90 test fstab --image vm/state/artix.zram-r19.qcow2
vm/lab.py --timeout 90 test dinit --image vm/state/artix.zram-r19.qcow2
```
