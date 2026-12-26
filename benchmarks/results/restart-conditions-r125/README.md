# Restart conditions — Artix KVM

Rynit release 0.1.0-53 adds `Restart=on-success`, `on-abnormal`, `on-abort`, and `on-watchdog` while retaining `no`, `on-failure`, and `always`. Restart classification preserves the main process exit category across startup timeout, watchdog termination, and cleanup. The compiled graph cache schema is v13.

The release-53 guest package build ran the complete workspace suite, including 77 core unit tests, 31 manager integration tests, and 6 migration tests. The live manager test distinguishes clean exits from failures, checks signal-based restart policies, and expires a notify service's watchdog. Artix PID 1 then ran the dedicated restart-policy target: clean exits restarted only under `on-success`, failed exits restarted under `on-failure`, signals restarted under `on-abnormal` and `on-abort`, and watchdog expiry restarted under `on-watchdog`.

The system-manager test reached its target in 53 ms after a 16 ms manager initialization. The Artix fstab and base smoke tests also passed on release 0.1.0-53. Dinit recovery passed on the same package image. All tested shutdowns were orderly, with root read-only and zero managed mounts remaining.

These are functional checks in one Artix KVM kernel/userspace. Cross-kernel behavior and physical deployment remain unverified. This run does not measure comparative boot speed.

`system-pid1.json` and `system-pid1.serial` contain the PID-1 policy run; `deploy.*`, `smoke.*`, `fstab.*`, and `dinit.*` retain package and boot evidence. The final QCOW2 is outside the repository at `$HOME/.cache/rynit-vm/artix.restart-policy-r127.qcow2` with its release-53 package base retained at `$HOME/.cache/rynit-vm/artix.restart-policy-r125.qcow2`.
