# Native fstab verification on Artix KVM

The `0.1.0-9` Artix packages booted with `rynit.fstab=native`. Rynit mounted ext4 on a scratch VirtIO disk and a nested tmpfs, allowed a soft dependency to fail, activated a manual mount on request, and mounted a path containing a space on first access. The suite verified the generated configuration with `rynalyze verify --fstab` and used `rynctl cat` to inspect an active generated unit. An invalid fstab edit was rejected during reload while the active graph stayed live. After restoring the valid entries, reload succeeded. Shutdown completed with zero managed mounts and a read-only root. Packaged guest serial log · Guest test result · Initial pilot

Forking, mount, automount, socket activation, timer and path activation, two-boot persistent logging, and console smoke tests passed on the same image. The separate Dinit entry reached its recovery marker and login prompt. Forking · Mount · Automount · Socket · Timer and path · Logging first boot · Logging second boot · Console smoke · Dinit recovery

The tests used four vCPUs, 4 GiB RAM, KVM with host CPU passthrough, a standalone compressed QCOW2 base and disposable boot writes. The fstab fixture creates its disk contents before launching Rynit. The results capture functional readiness and graceful teardown on that workload.

```sh
vm/lab.py --timeout 60 test fstab --image vm/state/artix.fstab.verified.qcow2
vm/lab.py --timeout 60 test forking --image vm/state/artix.fstab.verified.qcow2
vm/lab.py --timeout 60 test automount --image vm/state/artix.fstab.verified.qcow2
vm/lab.py --timeout 60 test smoke --image vm/state/artix.fstab.verified.qcow2
vm/lab.py --timeout 60 test dinit --image vm/state/artix.fstab.verified.qcow2
```
