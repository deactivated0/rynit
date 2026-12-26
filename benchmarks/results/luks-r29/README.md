# Encrypted storage and swap in Artix KVM

This is functional lifecycle validation, not a storage performance result.
The disposable Artix VM was booted with QEMU/KVM, host CPU passthrough, and
VirtIO disks. No host block devices or boot configuration were modified.

The graph compiler now inserts `rynit-device-mapper.service` whenever it sees
a direct `.crypt` unit or a crypttab-generated unit. Every mapping requires
and orders after this oneshot module loader, which runs `modprobe dm_crypt`
before `cryptsetup` opens a mapping. Rust tests cover both graph construction
paths. This makes device-mapper setup explicit instead of relying on concurrent
kernel module autoload during early boot.

The Artix package test used a 96 MiB LUKS2 data disk and a separate 32 MiB
LUKS2 swap disk. The key was generated inside the disposable guest. Results:

- Both mappings unlocked concurrently at boot; the ext4 filesystem mounted
  and the encrypted swap unit reported active. The test confirms the canonical
  `/dev/dm-*` path appears in `/proc/swaps`.
- The filesystem was stopped, the mapping closed, then reopened and remounted.
- Wrong and insecure key files were rejected; a pre-existing foreign mapping
  was not adopted; read-only mode was checked.
- An injected `cryptsetup` failure after mapping creation was cleaned up.
- Invalid crypttab reload was rejected while the active configuration remained
  usable.
- With both consumers stopped and mappings closed, the guest unbound the two
  VirtIO block devices. Unlock and mount requests failed while the devices
  were absent. Rebinding them restored the udev UUID aliases; clearing the
  failed unit states then allowed the encrypted filesystem and swap to start
  again. The test stopped both after recovery before requesting shutdown.
- The guest then unloaded `dm_crypt` and `dm_mod`, started a direct `.crypt`
  unit, and verified that the graph-generated module service reloaded the
  kernel support before opening and closing the mapping.
- Shutdown closed the filesystem, encrypted swap, and managed mappings. The
  VM reached kernel poweroff without forced cleanup, with root read-only and
  zero managed mounts.
- The same package image passed the Rynit smoke boot and the separate Dinit
  recovery boot.

The source suite passed `cargo fmt --check` and `cargo test --workspace
--locked`. The in-guest Artix package build produced `rynit 0.1.0-42`,
`rynit-tools 0.1.0-42`, and `rynit-services 0.1.0-42`. Logs and JSON summaries
are stored beside this report. The linked QCOW2 and package archives remain in
`$HOME/.cache/rynit-vm/`; their backing image is
`artix.cryptfix.qcow2`. These files are outside the repository and on `/home`,
not `$RYNIT_STORAGE`.

## Reproduction

From the repository root, with the existing Artix package image available:

```sh
export RYNIT_LAB_STATE=$HOME/.cache/rynit-vm
python3 vm/lab.py deploy --build-in-guest --with-extras artix --linked \
  --base "$RYNIT_LAB_STATE/artix.cryptfix.qcow2" \
  --output "$RYNIT_LAB_STATE/artix.dmgraph.qcow2"
python3 vm/lab.py --timeout 90 test luks \
  --image "$RYNIT_LAB_STATE/artix.dmgraph.qcow2"
python3 vm/lab.py test smoke --image "$RYNIT_LAB_STATE/artix.dmgraph.qcow2"
python3 vm/lab.py test dinit --image "$RYNIT_LAB_STATE/artix.dmgraph.qcow2"
```

The tested image hash is `8cf1f963431d6e34a6f3fad2924222dc11bc1631ff39bd97bc5327dada556d53`.
Package hashes:

- `rynit 0.1.0-42`: `b47fdb87b56080c47dac2c013d0438cce383174b16a75f908e2612a9b467370d`
- `rynit-services 0.1.0-42`: `0d1ea477955c6b6f90767c10860f0521fb4710b7cd58c3186742fc412d6ec6f0`
- `rynit-tools 0.1.0-42`: `aa0572a19b3155388f114a02a8be8602ce7b67cc4cdefd543e6074fef5c1f3f7`

This does not validate interactive or hardware-backed unlock, hotplug recovery,
other device-discovery implementations, or encrypted-storage performance.
