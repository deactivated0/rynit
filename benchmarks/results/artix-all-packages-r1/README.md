# Artix split package build r1

All seven Rynit Artix split packages were built from the current source tree inside the disposable Artix guest using the repository PKGBUILDs and `makepkg`, then installed with `pacman -U`. The `.pkg.tar.zst` artifacts are included.

## Package build and tests

The in-guest core PKGBUILD `check()` passed 141 Rust tests: 92 library tests, 34 manager integration tests, and the remaining binary/CLI test suites, with zero failures or ignored tests. The log contains the sealed-memfd tests. Optional compatibility, migration, gaming, and Artix PKGBUILDs built their current release binaries and service files; those PKGBUILDs do not define separate `check()` functions.

The installed image passed: Rynit smoke boot and orderly shutdown; the gaming cgroup lifecycle suite; the Artix profile fstab/device-service suite; and a separate Dinit recovery boot. Rynit shutdown reported root read-only and zero managed mounts remaining. Package build and all test serial logs and JSON reports are included.

## Environment and limits

- Artix x86_64 guest, 4 vCPUs, 4096 MiB, q35/KVM with host CPU passthrough, VirtIO storage/network and serial console.
- `makepkg` and `pacman -Syu` ran only in the disposable guest. The deployed linked QCOW2 backing chain is recorded in `image-info.json`; all test boots use snapshot mode. Host init, bootloader and essential host configuration were not touched.
- `source-files.sha256` inventories every file provided to the package source archive; `source-tree.sha256`, `input-hashes.txt`, and `SHA256SUMS` record source, build inputs, package artifacts, reports and logs.
- The guest is headless. This does not validate greeter pixels/input, real desktop graphics, physical audio, physical game performance, or Radeon RX 590 behavior. The smoke timings are not competitive benchmarks. Safe PID 1 lifecycle snapshot/descriptor transfer and `daemon-reexec` remain unimplemented.
