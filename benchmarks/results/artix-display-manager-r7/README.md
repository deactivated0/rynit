# Artix SDDM session integration

The Artix KVM guest completed an SDDM autologin into the packaged Rynit Wayland session. SDDM launched Xorg, PAM and elogind created session `1`, the Rynit user manager started, and Labwc announced Wayland readiness through its protocol probe. The guest then completed synchronized shutdown. The run used four vCPUs, 4 GiB RAM, QEMU's standard VGA device, and a disposable linked QCOW2 snapshot based on `artix.sddm.r7.qcow2`.

Observed guest values: SDDM PID 303, Xorg PID 405, user manager PID 904, SDDM PSS 11,296 KiB. The harness measured session readiness at 24.5 s from VM start and synchronized shutdown at 25.9 s. These are single-run integration timings, not comparative boot benchmarks.

An independent no-autologin run also started the SDDM greeter process and Xorg under `graphical.target`, then shut down cleanly. The host observed SDDM PID 303, greeter PID 872, and Xorg PID 431 in that run. This verifies process startup only; QEMU had no host display backend and no frame capture, so greeter rendering/input, physical display, RX 590 acceleration, and gaming performance remain unverified.

The same r10 image booted through its Dinit recovery entry and reached the recovery console (`qemu_status=0`).

Autologin machine report: guest-report.json. Serial evidence: guest.serial. Greeter process report: greeter-report.json. Greeter serial evidence: greeter.serial. Dinit report: dinit-recovery.json and serial evidence.
