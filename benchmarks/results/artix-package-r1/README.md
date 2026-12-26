# Artix core package build r1

The current Rynit source was built and tested inside a disposable Artix KVM guest using `makepkg`, then installed with `pacman -U`. The three rebuilt outputs (`rynit`, `rynit-tools`, `rynit-services`) are included under `packages/`. Optional packages already present in the base image were retained; they were not rebuilt in this run.

## Build and validation

- Guest: Artix x86_64, 4 vCPUs, 4096 MiB RAM, q35/KVM with host CPU passthrough, VirtIO disk/network and serial console.
- In-guest `pacman -Syu` confirmed current `base-devel` and Rust 1.100.1; `makepkg --noconfirm --force --clean` ran the PKGBUILD `build()` and `check()` stages.
- The in-guest Rust check passed 92 library tests, 34 manager integration tests, 3 CLI sleep tests and the other binary test suites (141 passed in total, zero failures). The serial log includes all three sealed-memfd tests.
- `pacman -U` installed the newly built core packages. Rynit PID 1 then passed the Artix smoke boot and orderly poweroff (root read-only, zero managed mounts remaining). A separate Dinit recovery boot reached its serial console.
- The deployed QCOW2 is linked to `artix.reexec-transport-r1.qcow2`; `image-info.json` records its backing file. QEMU tests use snapshots. No physical host init, bootloader, package database, or essential configuration changed.

The boot times are single-run smoke measurements, not benchmarks. These checks validate the Artix package build/install and normal boot; they do not implement or validate manager lifecycle snapshot/descriptor transfer or `daemon-reexec`. The package artifacts and raw serial logs are included. `source-files.sha256` inventories the exact source inputs by file; `source-tree.sha256` provides their aggregate content digest.
