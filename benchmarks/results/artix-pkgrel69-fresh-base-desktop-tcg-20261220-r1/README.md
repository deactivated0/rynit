# Artix pkgrel 69 fresh-base desktop validation

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

All seven saved Rynit packages were installed on a linked overlay of the
pristine Artix base. The installation completed the 214-package desktop
transaction and generated the current initramfs. `rynalyze verify` accepted
150 units and 125 ordering edges.

The image passed an authenticated headless Labwc/PipeWire login and logout
under both Rynit and Dinit, then passed the Rynit smoke and Dinit recovery
login. Smoke reported `RYNIT_ANALYZER_OVERHEAD_COMPLETE` and shut down with
root read-only, zero managed mounts, no forced cleanup, and QEMU status 0. All
four guest runs exited with QEMU status 0. The deployment log reports no
QCOW2 check errors.

This was QEMU TCG with 4 vCPUs and 4 GiB RAM. These runs establish functionality
only; their timings are not boot comparisons. The QEMU desktop is headless and
emulated. No GPU test or passthrough ran. One udev varlink warning occurred
while installing packages from the `init=/usr/bin/bash` setup shell; the
following Rynit and Dinit boots both ran the desktop services successfully.

The first smoke invocation powered off cleanly but the host harness rejected
the JSON report because a serial login banner followed the JSON before the
end marker. The harness now extracts the first complete JSON object and drops
trailing console text. Its two regression tests and the 142-test VM harness
suite pass, and the smoke rerun passes. The original parser failure trace is
retained below.

Further fresh-base scenarios also passed: two-boot persistent logging,
Dinit and systemd migration fixtures, native unit-type semantics, and the
gaming cgroup/broker lifecycle. SDDM autologin and the interactive greeter
also passed with a headless QEMU emulated Bochs display. The gaming run used 30
paired idle windows and 30 pairs of synthetic CPU frame work under TCG; these
measurements are functional diagnostics and are not game or hardware
performance results. The first systemd migration attempt exposed a missing
test-only Python dependency in the minimal base. The setup now installs Python
inside the disposable guest when needed, and the rerun passed. Both the
original failure traces and successful reruns are retained.

## Checks

- Full seven-package source build/check: 302 Rust tests passed, zero failed;
  shell completion checks passed. Package hashes are in the [pkgrel 69
  package report](../artix-pkgrel69-full-candidate-tcg-20261220-r1/README.md).
- Fresh-base package install: all seven packages installed on the unchanged
  `artix.base.qcow2` parent; the desktop transaction completed.
- `rynalyze verify`: 150 units and 125 ordering edges.
- Rynit desktop: authenticated login, Labwc/PipeWire readiness, logout, and
  QEMU status 0.
- Dinit desktop: authenticated login, Labwc/PipeWire readiness, logout, and
  QEMU status 0.
- SDDM: authenticated autologin desktop session and interactive greeter both
  passed with clean shutdown. The VM used only a headless emulated Bochs
  display; there was no physical GPU access or frame capture.
- Rynit smoke: analyzer overhead marker present; clean shutdown, read-only
  root, no managed mounts, no forced cleanup, and QEMU status 0.
- Dinit recovery: readiness marker and serial login prompt; QEMU status 0.
- Persistent logging: first and second logging boots both emitted their
  completion markers and shut down cleanly with root read-only and QEMU 0.
- Dinit migration: migrated units ran and Rynit shut down cleanly.
- systemd migration: migrated `Accept=yes` stream socket returned the expected
  35-byte payload; oneshot stop hooks and timer/path watchers passed, followed
  by clean shutdown. Its first run failed because Python was absent from the
  minimal guest; the setup now stages that test-only dependency.
- Native unit types: the fresh-base type-semantics scenario passed and shut
  down cleanly.
- Gaming subsystem: broker restart recovery, cgroup/affinity/resource policy,
  GameMode composition, and process cleanup passed. The 30-pair idle and
  synthetic CPU workload results are TCG-only diagnostics, not game FPS or
  physical GPU evidence.
- Host VM harness: 142 tests passed, including trailing-console-text JSON
  parsing. The original smoke parser failure is retained as a diagnostic.
- QCOW2 integrity: no errors found.

## Artifacts

- Fresh-base QCOW2 candidate
- Unchanged minimal Artix parent
- Seven package archives
- Fresh-base deployment log
- Rynit smoke trace
- Dinit recovery trace
- Rynit desktop trace
- Dinit desktop trace
- SDDM autologin desktop trace
- SDDM interactive greeter trace
- Persistent logging first boot
- Persistent logging second boot
- Dinit migration trace
- Systemd migration trace
- Unit-type semantics trace
- Gaming policy trace
- Initial systemd migration dependency failure
- Initial smoke parser diagnostic
- Harness regression log

### SHA-256

| Artifact | SHA-256 |
| --- | --- |
| Fresh-base QCOW2 candidate | `f494031be64cab6bbbe6382d39bae242025ab137ba1557ffb0c8186c4893f192` |
| Minimal Artix parent | `1bfdef5f159ac78a3bec9d8d5442199bfb738665ce7936254ec67f7d1a627c2e` |
