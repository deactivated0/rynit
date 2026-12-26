# Current-source Artix package and integration validation r1

This run used the repository's private QEMU 11.1.3 binary and KVM. It built
and installed the workspace's seven split packages inside an isolated
Artix x86_64 guest using the Artix PKGBUILDs. The linked working image lived
under `/tmp/rynit-lab-state`; the retained r116 Dinit recovery image was only
used as a backing image and was not modified. Package installation and guest
shutdown completed with QEMU status 0. The full deploy serial log records all
seven package versions and the core package's Rust test output.

## Validation

- The core package check passed 145 tests, including all core unit,
  configuration, manager, and CLI integration tests. Package subrecipes for
  optional tools do not define separate `check()` phases; the workspace test
  suite had also passed offline before this Artix package run.
- The installed current-source image passed the Rynit smoke test, reached
  `smoke.target`, remounted the root read-only, reported zero managed mounts,
  and powered off without forced shutdown.
- The Dinit recovery entry booted and reached `DINIT_RECOVERY_READY` and the
  serial login prompt.
- `rynit-gaming` passed its cgroup lifecycle, OOM, cleanup, topology, and
  GameMode-wrapper checks. Its 30-pair CPU-only synthetic workload measured
  the performance profile's P99 work interval 1.063 ms lower at the paired
  median than balanced (95% median-rank interval 0.515–1.301 ms lower);
  25 pairs favored performance, five favored balanced. The P95 interval also
  favored performance, while the P50 interval crossed zero. This is synthetic
  CPU work under sibling cgroup load, not game FPS or Radeon performance.
- The 30-pair one-second PID 1 idle sample set showed zero PID 1 runtime and
  context-switch deltas with the gaming socket on and off; PID 1 remained in
  `do_epoll_wait`. This is a PID 1 measurement, not a whole-system wakeup or
  power measurement.
- Artix fstab and device-service integration passed in a separate disposable
  QEMU overlay.

The seven unsigned package files and their SHA-256 manifest are retained in
`packaging/artix/artifacts/2026-12-13-r1`.
The deploy, smoke, Dinit, gaming, and Artix JSON and serial logs are stored
beside this report. The package-build VM image itself remains temporary under
`/tmp`; the persistent linked source image is documented in the
[current-source boot report](../artix-current-source-r1/README.md).

This validates package construction and the tested Artix services. It does
not establish rendered desktop readiness, real-game performance, physical
Radeon behavior, full systemd compatibility, or production readiness.
