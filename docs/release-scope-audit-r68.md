# Release-scope audit for Artix package 0.1.0-68

This audit reconciles the advertised Rynit interfaces with the current source,
Artix package set, and retained guest evidence. It records implementation
scope; passing this audit does not certify production readiness or full
systemd compatibility.

## Source and package basis

- Core, tools, and service packages: `rynit`, `rynit-tools`, and
  `rynit-services` `0.1.0-68`.
- Optional packages rebuilt from the same source snapshot:
  `rynit-artix` `0.1.0-22`, `rynit-compat` `0.1.0-5`,
  `rynit-migrate` `0.1.0-6`, and `rynit-gaming` `0.1.0-23`.
- The package set, install/upgrade, desktop, re-exec, rollback, and checksum
  evidence is collected in the [r68 integration report](../benchmarks/results/package-r68-integration-r1/README.md).
- The Artix package's optional-account tmpfiles fix was built and installed
  separately in a disposable TCG guest; the current r68/Artix-22 package set
  also passed a headless SDDM greeter and Wayland session after a test removed
  `/run/sddm` before service start. See the [package report](../benchmarks/results/package-r68-sddm-prestart-tcg-r3/README.md)
  and [live SDDM evidence](../benchmarks/results/package-r68-sddm-live-tcg-r1/README.md).
- The core parser's unit kinds are declared in `crates/rynit/src/config.rs`;
  public CLI dispatch is in `crates/rynit/src/bin/rynctl.rs`,
  `rynlog.rs`, and `rynalyze.rs`. Optional compatibility, migration, and
  gaming entry points live in their separate crates.

## Advertised interface cross-check

| Area | Implemented and covered scope | Explicit limits |
| --- | --- | --- |
| PID 1 and supervision | Single-threaded event loop, process reaping, pidfds where available, signal and deadline events, service lifecycle, restart budgets, cgroup placement, control IPC, and bounded event handling. Re-exec has a validated supported-state set and refuses unrepresented state. | Re-exec is not crash recovery after PID 1 has died following `execve`; unsupported in-flight work is refused. A process-group fallback cannot contain a descendant that creates a new session. Filesystem setup and synchronization can block. |
| Scheduling | Dependency ordering, critical-chain measurements, static estimates, opt-in learned estimates, CPU topology and pressure inputs, bounded dynamic concurrency, and system/user manager policy. | Adaptive scheduling is opt-in. The current-r68 30-pair headless desktop A/B measured a +41.1 ms median adaptive-minus-static difference (95% bootstrap interval −12.1 to +113.1 ms), which includes zero; the run does not establish a winner, so static remains default. See the report and raw traces. |
| Unit types | The parser supports simple, exec, oneshot, notify, forking, target, timer, path, socket, mount, automount, swap, and crypt units. The separately packaged service set includes Artix device, bus, network, login, desktop, storage, and logging examples. | This is a selected unit model, not the complete systemd directive or unit API. `Accept=yes` is limited to serial stream instances for simple/exec services; each socket unit has one listener. Direct automount requires autofs protocol v5 and Linux 6.8 or later. See [unit definitions](units.md), [sockets](sockets.md), and [automounts](automounts.md). |
| `rynctl` | Native status, lifecycle, enablement, masking, listing/filtering, dependencies, sockets/timers, editing, reload/re-exec, targets, shutdown, sleep delegation, and JSON forms are dispatched by the CLI. Gaming and migration are optional helper commands. | Parsed flags do not imply systemctl parity. Unsupported command/option combinations return errors; see the command's help and [unit reference](units.md). |
| systemctl compatibility | An independent optional `rynit-compat` package translates the documented command subset and supports selected JSON output forms. Optional `sd_listen_fds` and `sd_notify` adapters have separate configuration. | D-Bus compatibility is out of scope. `sd_notify` forwards readiness and watchdog messages from the supervised foreground PID only; status text and other notification operations are not supported. Unsupported flags/directives are rejected. |
| Logging | `rynlog` reads the bounded live ring and persistent archives. `rynlogd` is a separate optional worker with rotation, vacuum, boot selection, filtering, crash/torn-tail recovery, and optional syslog datagrams. Artix fault tests cover read-only storage, ENOSPC, and writer failure. | Persistence requires enabling the worker. Live subscribers can lose records when bounded buffers fill; syslog forwarding has no retry queue. The archive failure tests do not establish physical power-loss durability. See [logging limits](logging.md). |
| Performance analysis | `rynalyze` reports manager/target timings, unit timings, critical chain, SVG and DOT output, configuration verification/security findings, manager cumulative CPU time, page faults, memory/context-switch counters, and available PSI. | Firmware/bootloader timing needs an external source. The CLI does not claim all requested hardware counters or infer desktop/game performance. `security` is a configuration review, not proof of isolation. See [analysis scope](performance-analysis.md). |
| Artix desktop | The optional Artix package provides selected udev, D-Bus, elogind, NetworkManager, seatd, polkit, SDDM, Labwc, PipeWire, WirePlumber, and Quickshell integration. Current r68/Artix-22 TCG evidence includes the SDDM greeter, authenticated headless Wayland session, and PID 1 re-execution preserving eight system-service process identities. Prior r66/Artix-21 KVM evidence supplies three repeated SDDM re-execution runs. | Selected package/kernel configurations are tested, not every Artix installation or physical device. The QEMU display is emulated; it does not validate rendered graphics, physical GPU behavior, or game performance. TCG timing is not performance evidence. Network tests use virtual adapters. |
| Gaming | Optional cgroup-v2 launch profiles, per-game overrides, CPU affinity, a socket-activated bounded broker, pidfd cleanup, and explicit GameMode composition are implemented. Artix checks cover lifecycle, controller settings, cleanup, and synthetic CPU contention. | No GPU gaming test, GPU passthrough, rendered game, FPS, or physical input-latency test is performed. Synthetic CPU data is not game-performance evidence. GameMode's GPU policy effects are not verified. |
| Migration and packaging | The combined `rynit-migrate` package converts selected flat Dinit and systemd service definitions into a staged native directory. Seven split packages build and install in Artix; Dinit remains available for recovery in the test VM. | Migration is not a live init switch and is not a lossless importer for arbitrary Dinit/systemd configurations. Unsupported directives and conversions that change ordering are reported. `rynit-migrate` is one package, not separate Dinit/systemd packages. |

## Gate evidence and disposition

The r68 integration report records the fresh all-package build, package checks,
install and upgrade, current-package smoke/type/graph tests, authenticated
desktop readiness, desktop PID 1 re-exec, Dinit recovery, rollback to the
immediately preceding compatible package set, and artifact checksums. It also
retains the failed first smoke attempt and identifies the older package set
that is not a supported rollback.

The listed limitations are intentional, documented scope boundaries. The
source, CLI, package layout, and guest evidence agree on those boundaries.
Gate 3 can therefore close for this package snapshot. Gates 4 and 5 remain
open: current-source competitive benchmarks/profile coverage and a release
candidate are still required. Historical benchmark results remain historical;
they do not prove that package `0.1.0-68` is faster than another init system.

No GPU test or passthrough was run. VM images, caches, and reports are kept
under `$RYNIT_WORKSPACE`; no host boot configuration was changed.
