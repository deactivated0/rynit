# Native swap on Artix KVM

Rynit 0.1.0-18 activated an fstab swap file on a managed ext4 mount, activated and stopped a manual swap file and a separate VirtIO block device, and checked their priorities in `/proc/swaps`. A missing `nofail` device left boot available. Rynit rejected a start on a swap file previously enabled with `swapon`, leaving the pre-existing area and its priority intact. It released the remaining managed swap file during shutdown before unmounting the backing filesystem. The guest reported zero remaining managed swap areas and mounts, and a read-only root. Guest trace

Mount, automount, general smoke and Dinit recovery suites also passed. The test uses preformatted swap areas, an absolute source path and an essentially idle guest. Memory-pressure behavior, ZRAM and encrypted swap remain unverified. Mount · Automount · Smoke · Dinit recovery

```sh
vm/lab.py --timeout 240 deploy --build-in-guest --linked \
  --base vm/state/artix.polkit-r8.qcow2 --output vm/state/artix.swap-r18.qcow2
vm/lab.py --timeout 90 deploy --refresh-fixtures --linked \
  --base vm/state/artix.swap-r18.qcow2 --output vm/state/artix.swap-r18-verified.qcow2
vm/lab.py --timeout 90 test fstab --image vm/state/artix.swap-r18-verified.qcow2
```
