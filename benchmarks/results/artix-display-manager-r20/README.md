# Artix desktop and SDDM validation, 2026-12-15

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Changes

The Artix integration package now installs `rynit-sddm.conf`, which creates `/run/sddm` with the `sddm` account before a graphical target starts. The package-provided SDDM tmpfiles rule only creates `/var/lib/sddm`; the Xauthority file needs the separate runtime directory. A new `tmpfiles-setup.service` runs `etmpfiles --create --boot` after device setup. `artix-foundation.target` and `dbus.service` require it, and the session/display-manager ordering now waits for the foundation and elogind. `rynit-artix` depends on `etmpfiles` and is packaged as version `0.1.0-20`.

The headless SDDM test now supplies QEMU's emulated `bochs-display` device. This provides a virtual DRM seat for elogind and Xorg while QEMU's display backend remains `none`. There is no physical GPU or GPU passthrough. The test checks process/session readiness only; it does not capture pixels, measure gaming performance, or run a game.

## Guest and build

- Artix x86_64, kernel and initramfs `7.3.8-artix1-1`, 4 vCPUs, 4096 MiB RAM, KVM, VirtIO disk/network, linked disposable QCOW2 overlay.
- Rynit core packages `0.1.0-61`; `rynit-artix 0.1.0-20` was built and installed inside the Artix guest.
- The final image used the kernel/initramfs exported from that guest so its DRM modules matched `/lib/modules`. Earlier diagnostics booted the older `7.3.6` kernel against the upgraded root and correctly reported that `bochs_drm` was unavailable; those failures are not counted as passing runs.
- The QCOW2 image stayed in `/tmp/rynit-compare-r61` and is not part of this artifact bundle. Package archives and raw serial/JSON evidence are retained here; the Games2 filesystem had only about 533 MiB free.
- The final linked image passed `qemu-img check` after the boot tests. The comparison image and its backing chain are temporary and are not represented as a downloadable boot image.

## Results

| Check | Result |
|---|---|
| `rynalyze verify` and package deployment | Passed; package build and refresh traces are retained |
| Artix foundation | Passed; target ready in 15 ms; orderly shutdown, QEMU status 0 |
| SDDM greeter | Passed; Xorg and greeter PIDs observed; readiness at 5,609 ms; orderly shutdown |
| SDDM autologin | Passed; Xorg, elogind session, Rynit user manager and Wayland readiness observed; readiness at 6,758 ms; orderly shutdown |
| Headless desktop | Passed; Labwc, PipeWire, WirePlumber and polkit agent active; desktop readiness at 7,999 ms; aggregate 53,269 KiB PSS, 86,376 KiB RSS, 24 threads; clean teardown |
| Rust workspace | `cargo test --workspace --locked`: 249 passed, 0 failed, 0 ignored |
| Python VM harness | 69 passed, 0 failed |
| Socket activation descriptor integration | Passed cyclic remapping, notification relocation, descriptor identity/inheritance, and rejection cases |

The desktop readiness sample is a functional single-boot measurement, not a boot benchmark or a comparison with Dinit. Greeter pixels/input and physical graphics remain unverified. No GPU gaming test or passthrough was run.

## Evidence

- Package build: `package-build.json`, `package-build.serial`
- Final fixture refresh: `fixture-refresh.json`, `fixture-refresh.serial`
- SDDM greeter: `sddm-greeter.json`, `sddm-greeter.serial`
- SDDM autologin: `sddm-autologin.json`, `sddm-autologin.serial`
- Desktop session: `desktop-session.json`, `desktop-session.serial`
- Artix integration: `artix-integration.json`, `artix-integration.serial`
- Host tests: `rust-workspace-tests.log`, `python-harness-tests.log`, `fd-activation-test.log`
- Relevant source checksums: `SOURCE_SHA256SUMS`
- Evidence checksums: `SHA256SUMS`
- Package archives and checksums: `artifact bundle`
