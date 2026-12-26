# Artix desktop session and display manager validation, r36

This is a current-source, in-guest package build and integration run. The VM installed Rynit `0.1.0-31`, `rynit-artix 0.1.0-14`, and the Artix desktop packages on a disposable QCOW2 overlay. The guest updated to Artix kernel `7.3.8.artix1-1`; all package operations and package builds ran inside QEMU. The Dinit recovery test passed on the same image.

## Verified behavior

- The authenticated elogind session started the packaged Labwc session through a private D-Bus bus.
- Labwc reached Wayland compositor readiness; PipeWire and WirePlumber became ready; the polkit-gnome agent was supervised and its process accounted for.
- Rynit reported the user manager's static scheduler policy and zero learned estimates. Session service teardown completed in 16.5 ms in this run.
- The captured headless desktop profile used 18 threads and 43,665 KiB combined PSS. Labwc used Pixman software rendering in QEMU.
- PipeWire played and QEMU captured a 523 Hz / 877 Hz two-tone PCM signal through emulated Intel HDA. This validates the virtual audio path, not physical latency or sound quality.
- SDDM's autologin path reached a Wayland session and shut down cleanly. The separate interactive-greeter path verified SDDM, greeter, and Xorg processes and clean shutdown.
- Dinit recovery booted to the serial console successfully.
- The current gaming package passed its Artix lifecycle fixture: CPU/I/O controllers were available, balanced/performance weights changed as configured, and crash, detached-descendant, and cancelled-launch cleanup markers all completed.

## Diagnostic failures retained

Earlier disposable images exposed stale package combinations: one had old core binaries without the scheduler status line; later images had current core binaries and polkit packages but an older `rynit-artix` launcher that selected `labwc-session.target` instead of `labwc-desktop.target`. The failed JSON and serial traces are under `failed/`. Rebuilding and installing the current `rynit-artix 0.1.0-14` package fixed the mismatch; the r36 desktop, audio, display-manager, greeter, and recovery checks then passed. The test assertions were retained.

## Limits

This uses headless Labwc and Pixman software rendering, plus QEMU std VGA. It does not test the Radeon RX 590, physical display output, input, gaming FPS/frame times, or native audio latency. The greeter test checks process readiness only and does not capture pixels or inject keyboard/mouse input. A real polkit authentication prompt remains unverified.

## Artifacts

The report includes the in-guest-built `rynit-artix` package, deployment/package log, serial logs, JSON measurements, and earlier failures. The QCOW2 images remain in `vm/state/` on `$RYNIT_STORAGE`. `SHA256SUMS` verifies report files.

Reproduce with the project scripts:

```sh
python3 vm/lab.py --timeout 1800 deploy --build-in-guest --with-extras artix \
  --linked --base vm/state/artix.desktop-session-r34.qcow2 \
  --output vm/state/artix.desktop-session-r36.qcow2
python3 vm/lab.py --timeout 90 test gaming --image vm/state/artix.desktop-session-r36.qcow2
python3 vm/lab.py --timeout 90 test desktop --image vm/state/artix.desktop-session-r36.qcow2
python3 vm/lab.py --timeout 90 test desktop-audio --image vm/state/artix.desktop-session-r36.qcow2
python3 vm/lab.py --timeout 60 test dinit --image vm/state/artix.desktop-session-r36.qcow2
python3 vm/lab.py --timeout 90 test display-manager --image vm/state/artix.desktop-session-r36.qcow2
python3 vm/lab.py --timeout 90 test display-manager-greeter --image vm/state/artix.desktop-session-r36.qcow2
```
