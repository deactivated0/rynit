# Artix installation and recovery

The lab requires an x86_64 host, working `/dev/kvm` access, QEMU with user-mode networking and SeaBIOS, Python 3.11 or later, Rust, Linux-PAM for the session test fixture, `bsdtar`, util-linux, e2fsprogs and GnuPG. The project was developed from an unprivileged Artix host session with QEMU binaries extracted from signed distribution packages under `vm/state/vendor/`. A normally installed QEMU works as well. Run `vm/fetch-qemu-artix.sh` on Artix to provision a local copy without changing the host package database. The provisioning boot uses the official signed Artix base Dinit ISO. [Artix installation media and signing key](https://artixlinux.org/download.php)

```sh
vm/fetch-iso.sh
vm/lab.py provision
vm/lab.py deploy
vm/lab.py test grub
vm/lab.py test smoke
vm/lab.py test socket
vm/lab.py test mount
vm/lab.py test automount
vm/lab.py test forking
vm/lab.py test fstab
vm/lab.py test zram
vm/lab.py test swapfile
vm/lab.py test dinit
vm/lab.py --timeout 75 test shutdown-timeout
```

`provision` creates a fresh 12 GiB virtual device. The live guest formats that virtual device, installs Artix with Dinit, builds the initramfs and installs guest GRUB. `deploy` derives a QCOW2 overlay from this base and writes Rynit into the guest. The deployment defaults to a standalone QCOW2. Add `--compress` to compress that image or use `--linked` during development to retain the backing image at its original path. The guest's kernel and initramfs are extracted with unprivileged userspace tools for direct-kernel tests. Serial logs and results live under `vm/state/` by default. VM images, overlays, scratch files, QEMU caches, and host Cargo caches must stay on the same Games2 filesystem as `vm/state/`. `RYNIT_LAB_STATE`, `RYNIT_LAB_SCRATCH`, `CARGO_HOME`, and `CARGO_TARGET_DIR` overrides are checked before use and rejected if they resolve to another filesystem. `scripts/build.sh` applies the same filesystem guard to temp, XDG, Cargo, PGO, and `--target-dir` paths; `scripts/build.sh check-storage` prints the resolved paths without compiling. If Games2 lacks the required free space, the VM runner stops before creating VM artifacts; it never falls back to the home SSD or `/tmp`. The guest uses NAT with no forwarded ports.

The VM root disk uses `cache=none` by default for consistent benchmark I/O. On a slow spinning disk, functional tests can opt into host page caching with `RYNIT_LAB_DISK_CACHE=writeback`; snapshot tests still discard guest writes when QEMU exits. Keep the default cache mode when collecting or comparing performance measurements.

Run `vm/lab.py deploy --build-in-guest --output vm/state/artix.packaged.qcow2` to compile the split Artix packages with `makepkg` as a dedicated unprivileged guest user, then install them with guest pacman. Packaging creates `rynit`, `rynit-tools`, and `rynit-services`. The compatibility, migration, gaming and Artix profile packages are opt-in. Pass `--with-extras` alongside `--build-in-guest` to build all four, or provide one name such as `--with-extras artix`. The package export for `artix.packaged.qcow2` lives in `vm/state/packages/artix.packaged/`. To export artifacts from an already installed image, run `vm/lab.py export --image vm/state/artix.packaged.qcow2 --packages`; the lab requires 1 GiB of free scratch space on Games2 and stops if that space is unavailable. It writes extracted package files under `vm/state/packages/artix.packaged/`. Copy the desired PKGBUILD to the checkout root and run `makepkg` as a build user inside an Artix VM. [Artix device and system bus profile](artix-foundation.md)

After building the optional migration package, `vm/lab.py test dinit-migrate --image IMAGE` validates Dinit dry-run and staging, generated service fields, restart-delay behavior under Rynit PID 1, and clean shutdown. `vm/lab.py test systemd-migrate --image IMAGE` checks a migrated `Accept=yes` Unix stream socket and its native Rynit service. Run `vm/lab.py test dinit --image IMAGE` to verify the preserved Dinit recovery entry on the same guest image.

To install previously built packages in a fresh disposable overlay without compiling Rust inside the guest, pass their directory to `--install-packages`. The host checks archive names and `.PKGINFO`; pacman installs the packages in the Artix VM. The three core packages are required. This is useful for repeatable release comparisons and keeps privileged package changes inside the guest:

```sh
vm/lab.py deploy --install-packages /path/to/rynit-packages \
  --compare-guest --linked --base vm/state/artix.base.qcow2 \
  --output vm/state/artix-r58-release-compare.qcow2
```

The `rynctl` shell completions are installed with `rynit-tools` for Bash, Zsh and Fish. Bash loads from the standard bash-completion directory; Zsh discovers `_rynctl` after `compinit`; Fish loads its vendor completion automatically.

## Recovery

Rynit and Dinit have distinct entries in the guest GRUB serial menu. If the Rynit entry fails to start, reset or power-cycle the machine, wait for GRUB, and select **Artix Linux (Dinit recovery)**. Dinit uses the same root filesystem without executing Rynit, so it can start the recovery marker and console getty while `/usr/bin/rynit` is unavailable. Keep the Dinit entry; any physical test must leave Dinit as the default and Rynit as a separate entry. The VM-only `test rollback` scenario verifies this path by hiding Rynit's executable on a disposable overlay, observing the initramfs emergency shell, and then booting Dinit from GRUB. It does not alter the persistent base image. If the filesystem or GRUB itself is damaged, attach the verified Artix ISO and use its rescue environment. The default guest has a locked root account; assign a guest-only password or authorized key through the rescue environment if interactive authentication is needed.

`vm/lab.py test dinit` checks the recovery marker and serial login prompt. Passing `--image` with a deployed image selects its Dinit GRUB entry and verifies recovery on that disk. `vm/lab.py test rollback --image IMAGE` injects a missing-Rynit-init failure on a temporary overlay, then confirms that the GRUB Dinit entry reaches its recovery marker and login prompt. New experiments should derive fresh overlays from the base image. The VM harness detects explicit guest failure markers, kernel panics and readiness timeouts, then preserves the relevant serial log. Interactive launches and tests use disposable disk writes.

`vm/lab.py test dinit-marker-failure --image IMAGE` creates a disposable overlay, makes the recovery diagnostic marker unavailable inside that guest and verifies that Dinit still reaches serial login. The marker uses a bounded soft dependency so its failure does not prevent the recovery getty from starting. [Recovery test evidence](../benchmarks/results/dinit-recovery-order/README.md)

The validated Artix guests use the stock Artix kernel and cover the console and a headless labwc session. The optional `rynit-artix` package installs a `Labwc (Rynit)` Wayland session entry; its launcher passed headless tests and SDDM integration tests for greeter process startup and an autologin desktop session. Rendered greeter output and input remain unverified. The host used a Ryzen 5 3600 and CachyOS. RX 590 and a native CachyOS guest remain separate validation work. Physical bootloader testing requires a separate boot entry with Dinit kept as the default, a tested recovery medium and explicit approval before any host change. [Headless desktop setup](desktop-session.md) · [SDDM session tests](../benchmarks/results/artix-display-manager-r7/README.md) · [Wayland session package results](../benchmarks/results/artix-desktop-session-r31/README.md)
