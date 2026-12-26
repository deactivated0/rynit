# Quickshell and RTKit Artix desktop check

## Result

The Artix guest installed Quickshell `0.3.2-1` and RTKit `0.14-2` through the updated desktop installer. The package transaction installed those two packages and five required dependencies; it did not upgrade the guest kernel or run a full system upgrade. Deployment completed in 34.6 seconds.

The Rynit user session then:

- Started the `qs` process and verified its default QML panel emitted the Wayland readiness marker.
- Queried `wl_compositor`, `xdg_wm_base`, and `wl_output` through the session's Wayland socket.
- Reached the RTKit system D-Bus service and checked PipeWire logs for RTKit fallback warnings.
- Shut down the desktop user manager and session cleanly.

The headless desktop test passed with QEMU status 0. Its desktop-ready marker arrived at 21,376 ms, including console login, authentication, service startup, and probes. The test recorded 53,405 KiB aggregate PSS for its measured set of Rynit, D-Bus, Labwc, PipeWire, WirePlumber, and the polkit agent; this set does not include Quickshell or RTKit. This is a functional one-run result, not a boot benchmark or a measurement of a full graphical desktop.

The same deployed image booted Dinit recovery to `DINIT_RECOVERY_READY` and exited with QEMU status 0. No host init or bootloader was changed. No GPU, GPU-passthrough, or gaming test was run. Labwc used the headless backend with pixman software rendering.

## Configuration and limits

- Artix x86_64 guest, 4 vCPUs, 4096 MiB, QEMU/KVM, VirtIO devices.
- Rynit packages `0.1.0-61`; Artix integration package `0.1.0-20`; kernel `7.3.8-artix1-1`.
- Quickshell and RTKit package versions are recorded in the deployment serial log.
- The qcow2 image was a disposable linked image in `/dev/shm/rynit-recovery`; only compact logs, JSON, and hashes are kept here because the Games2 filesystem is nearly full. Recreate it from the Artix base and saved Rynit package archives using the commands below.
- This validates the compositor protocol and shell process under software rendering. It does not validate physical display output, RX 590 behavior, real-time audio latency, or game performance.

## Reproduction

Run from the repository root. The test uses RAM-backed VM state so it does not add a large image to the nearly full Games2 filesystem.

```bash
export RYNIT_LAB_STATE=/dev/shm/rynit-recovery
export CARGO_TARGET_DIR="$RYNIT_LAB_STATE/check"
mkdir -p "$RYNIT_LAB_STATE/installed/artix.sddm.r10.qcow2"
cp vm/state/artix.sddm.r10.qcow2 "$RYNIT_LAB_STATE/"
cp vm/state/installed/artix.sddm.r10.qcow2/{vmlinuz,initramfs} \
  "$RYNIT_LAB_STATE/installed/artix.sddm.r10.qcow2/"
vm/lab.py --timeout 180 deploy --vm-reexec-test \
  --install-packages packaging/artifacts/2026-12-15-reexec-desktop-r1 \
  --desktop-guest --linked \
  --base "$RYNIT_LAB_STATE/artix.sddm.r10.qcow2" \
  --output "$RYNIT_LAB_STATE/artix.desktop-targeted-install.qcow2"
vm/lab.py --timeout 180 test desktop \
  --image "$RYNIT_LAB_STATE/artix.desktop-targeted-install.qcow2"
vm/lab.py --timeout 120 test dinit \
  --image "$RYNIT_LAB_STATE/artix.desktop-targeted-install.qcow2"
```

The deployment and both tests' raw serial logs and machine-readable reports are in `raw/`. Verify them with `sha256sum -c SHA256SUMS`.
