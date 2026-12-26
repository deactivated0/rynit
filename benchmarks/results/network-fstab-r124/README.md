# Network fstab integration — Artix KVM

This run validates the packaged Artix network-mount path and the native fstab dependency graph in an isolated QEMU VM. The guest used the Artix `rynit`, `rynit-tools`, and `rynit-services` packages at release `0.1.0-52`; the VM was based on the locally built Artix image and booted with `rynit.fstab=native`.

The test reached `fstab-lab.target` in 342 ms after manager initialization (19 ms). It brought NetworkManager online, confirmed the generated NFS mount unit requires and follows `network-online.target`, exercised a `nofail` mount failure, and completed shutdown without force, with the root filesystem read-only and zero managed mounts remaining. The guest was powered off successfully (`qemu_status=0`).

This is a dependency, readiness, soft-failure, and shutdown test. The guest kernel returned `EIO` when starting the loopback NFS server, so a successful live NFS mount was not demonstrated. External NFS or CIFS interoperability is unverified. The test does not support a claim about network-mount startup speed.

Files:

- `test.json` and `test.serial`: fstab suite result and complete serial log.
- `deploy.json` and `deploy.serial`: package deployment result and serial log.
- QCOW2 image retained outside the repository at `$HOME/.cache/rynit-vm/artix.network-fstab-r124n.qcow2`.
