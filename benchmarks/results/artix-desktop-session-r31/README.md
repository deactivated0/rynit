# Artix Wayland session package, r31

The optional `rynit-artix` package now installs `Labwc (Rynit)` at `/usr/share/wayland-sessions/rynit-labwc.desktop` and a session launcher at `/usr/lib/rynit/rynit-desktop-session`. The launcher requires a non-root elogind session with a private `XDG_RUNTIME_DIR`, seeds missing packaged units under the user's Rynit configuration, preserves existing unit files, exports Wayland desktop identity, and uses an existing D-Bus session or creates one with `dbus-run-session`.

The package was rebuilt in the Artix guest as `rynit-artix 0.1.0-10`. The installed session launcher passed the headless labwc test using both D-Bus paths. The test checks the packaged session entry, copies a missing PipeWire unit, verifies a customized `labwc.service` remains intact, starts the compositor and media services, queries Wayland and PipeWire readiness, and stops all user services cleanly. The headless session used 17 threads across five measured processes. In the final run the combined PSS was 36,628 KiB; the user Rynit manager used 791 KiB PSS and one thread.

The audio run played and captured a two-tone signal through QEMU's emulated Intel HDA device and PipeWire. This verifies the VM audio route only; it does not measure physical audio latency or GPU performance. Dinit recovery also booted successfully from the packaged image. SDDM greeter/Xorg process startup and an autologin Wayland session passed separate KVM tests; rendered greeter pixels, interactive input, and physical graphics remain untested.

## Reproduce

```sh
python3 vm/lab.py --timeout 180 deploy --build-in-guest \
  --with-extras artix --desktop-guest --linked \
  --base vm/state/artix.async-launch-r30.qcow2 \
  --output vm/state/artix.desktop-session-r31.qcow2
python3 vm/lab.py --timeout 90 deploy --refresh-fixtures --desktop-guest --linked \
  --base vm/state/artix.desktop-session-r31.qcow2 \
  --output vm/state/artix.desktop-session-r32.qcow2
python3 vm/lab.py --timeout 90 test desktop \
  --image vm/state/artix.desktop-session-r32.qcow2
python3 vm/lab.py --timeout 90 test desktop-audio \
  --image vm/state/artix.desktop-session-r32.qcow2
python3 vm/lab.py --timeout 60 test dinit \
  --image vm/state/artix.desktop-session-r31.qcow2
```

The r32 child refreshes only test fixtures on the r31 packaged image. It does not change the package. Raw deploy, desktop, audio and Dinit serial logs and JSON reports are stored beside this file. `SHA256SUMS` records both QCOW2 artifacts and the built package.
