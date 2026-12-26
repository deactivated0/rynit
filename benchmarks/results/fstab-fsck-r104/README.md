# Artix native fstab filesystem checks

This is functional filesystem integration evidence. It is not a performance
comparison or proof of every Linux filesystem checker's behavior.

## Implementation

For non-root block-device entries with fstab pass number 1 or 2, the native
fstab compiler creates a oneshot `*-fsck.service` and orders its mount after
that service. The helper invokes `/usr/bin/fsck -p -t TYPE DEVICE` directly,
without a shell. A successful check or corrected errors permit mounting;
reboot-required and uncorrectable results fail the dependency. Pass number 0
skips checking. Boot-scheduled pass-2 check services order after every
boot-scheduled pass-1 check service. Checks belonging to `noauto` and
automount entries remain deferred.

Supported checkers are ext2/3/4, FAT, exFAT and F2FS. The checker packages are
optional dependencies. Root is owned by initramfs; API and pseudo filesystems
cannot request this manager-run check. Network filesystems, checkers for other
filesystem types, and interactive repair are unsupported.

## Artix VM results

- The current host `cargo test --workspace` run passed all 109 tests, including
  the pass-phase graph test and fsck helper status tests for clean/corrected,
  reboot-required, uncorrectable and signal-terminated results.
- Artix `makepkg`'s `check()` passed 97 tests for the core package's default
  members. The separate workspace run also covers compatibility, migration
  and gaming crates.
- Artix `makepkg` built and tested the split `rynit`, `rynit-tools` and
  `rynit-services` packages as the unprivileged guest builder. Pacman installed
  all three on a clean base image. The packaged `rynit` archive contains
  `/usr/lib/rynit/rynit-fsck` and declares checker utilities as optional
  dependencies.
- The optional `rynit-artix` package was then built and installed so the test
  image had its documented `devices.target` and udev coldplug services. The
  guest created two ext4 VirtIO disks and forced checks on both. The fstab
  deliberately listed the pass-2 disk before the pass-1 disk. The generated
  services both became active; `rynlog` monotonic timestamps confirmed pass 1
  completed first. The complete fstab suite passed and all managed swaps and
  mounts were released.
- Rynit smoke boot and the separate Dinit recovery boot passed on the same
  package-installed image. Each QEMU run exited with status 0; Rynit runs shut
  down without forced cleanup, with root read-only and zero managed mounts.
- `qemu-img check` reported no errors for the linked package image.

The direct-binary diagnostic candidate is `artix.fstab-fsck-r104.qcow2`. The
latest package image is `artix.fstab-package-artix-r111.qcow2` (`rynit
0.1.0-41`), linked to r110 and installed through pacman. Keep its backing
chain. Package artifacts and hashes are retained beside this report. The
pass-phase change was built and retested in r111.

## Reproduction

From the repository root, with the Artix image and its backing chain available:

```sh
cargo fmt --all
cargo test --workspace
cargo build --release --locked --bins
python3 vm/lab.py --timeout 1800 deploy --build-in-guest --with-extras artix \
  --base vm/state/artix.fstab-package-artix-r110.qcow2 \
  --output vm/state/artix.fstab-package-artix-r111.qcow2 --linked
python3 vm/lab.py --timeout 300 test fstab \
  --image vm/state/artix.fstab-package-artix-r111.qcow2
python3 vm/lab.py --timeout 300 test dinit \
  --image vm/state/artix.fstab-package-artix-r111.qcow2
python3 vm/lab.py --timeout 180 test smoke \
  --image vm/state/artix.fstab-package-artix-r111.qcow2
```

Binary hashes from the tested release build:

- Package image r111: `fe40ce73a891ec89679f71233bbb123e5dd9190c351533afd181a4b4cc4a98b1`
- `rynit 0.1.0-41`: `a3702e6d6ee0f8a881b8c287bf429530e8e5d132c42d0b29fc890135962a017a`
- `rynit-artix 0.1.0-14`: `72a7d0616c435d1bd9da9d5042cba2d494083a960dccd7bab6cfdd5351f75de2`
- `rynit-services 0.1.0-41`: `5631df0195368dbeb74b2db01b82c67db2bd96ca26a2cf4c6fb583d18684b57e`
- `rynit-tools 0.1.0-41`: `f57d1c47821a1f5c08a0f5cdb0aa9cdc006fbee852e2685f6d7df6e192a60a96`

Serial logs and JSON summaries are retained beside this report. Earlier failed
attempts are preserved in VM state: an upgrade over manually staged files
correctly hit pacman file conflicts; an initial clean minimal install lacked
desktop fixture dependencies; and the minimal package profile lacked the
optional Artix device target required by the broader fstab fixture. They were
not counted as passes. The final r111 test image includes the Artix profile.
