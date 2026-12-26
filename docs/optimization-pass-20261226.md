# Bounded optimization pass — 2026-12-26

This pass focused on measurable boot-path work and verification of the current
command surface. It did not run a competitive benchmark campaign.

## Finite checklist

- [x] Inspect the current source tree and VM artifacts once; keep VM images,
  caches, logs, and temporary files under `$RYNIT_STORAGE`.
- [x] Reduce avoidable allocations during manager startup without changing
  service behavior.
- [x] Exercise documented `rynctl`, `rynlog`, and `rynalyze` operations in the
  VM smoke and integration scenarios; check expected results and statuses.
- [x] Keep Dinit recovery available and verify a Dinit recovery boot.
- [x] Build the workspace, run existing Rust checks and tests, and run the VM
  boot, recovery, migration, logging, graph-cache, and gaming functional tests.
- [x] Record the limits of this pass without presenting TCG timings as
  performance evidence.

## Changes

- `Manager.sources` now reserves capacity based on expected event producers
  (activation watches, service streams, notification and exec-status sources,
  hooks, and optional cgroup/storage sources) instead of starting with one
  slot per unit. A unit test checks the capacity estimate.
- The analyzer configuration example now includes the system, migrated, and
  package unit directories in search order, so dependency verification sees
  the full configured graph.
- `rynctl --help` now lists the already-supported optional `migrate` and
  `gaming` helpers. VM fixtures check their helper help output and exercise the
  Dinit, systemd, and gaming operations.
- VM smoke coverage checks the documented management, logging, and analysis
  operations, including both `rynalyze learn` outcomes: the expected error
  when collection is disabled and successful profile recording when the VM
  boots with `rynit.learn=1`. The isolation scenario also checks the `rescue`
  and `emergency` aliases; the seccomp scenario checks user-manager `exit`.
- The VM harness now accepts a JSON report when the serial login prompt shares
  its line, and rejects duplicate post-reexec notification events.

## Verification

- `cargo fmt --all -- --check` — passed.
- `cargo check --workspace --all-targets` — passed.
- `cargo clippy --workspace --all-targets -- -D warnings` — passed.
- `cargo test --workspace --lib --bins --tests --locked` — passed.
- `PYTHONPATH=$RYNIT_WORKSPACE/vm TMPDIR=$RYNIT_WORKSPACE/vm/state/tmp python3 -m unittest test_lab test_lab_state` — 164 tests passed.
- Current-image VM smoke boots with learning off and on — passed, with clean
  poweroff. Dinit recovery, isolation (including `rescue` and `emergency`),
  user-manager exit, two-phase logging recovery, graph-cache recovery,
  encrypted storage, Dinit migration, systemd migration, and gaming
  cgroup/CLI functional scenarios — passed.
- The logging scenario needed a 180-second timeout under TCG and completed both
  phases. Suspend and hibernate were checked with a stub `loginctl` for
  argument forwarding and exit-status propagation; the VM itself was not
  suspended.
- Separate `rynctl reboot` and `rynctl halt` checks from the preceding image
  reached clean shutdown states. Their command implementation was unchanged in
  this pass.

The validated Rynit VM image is
`$RYNIT_WORKSPACE/vm/state/artix-bounded-opt-r3-20261226.qcow2`. VM execution
used QEMU TCG because KVM was unavailable to this account. Therefore these runs
verify functionality, not boot-speed performance. The gaming frame proxy was
skipped under TCG, and no GPU test or GPU passthrough was run.

No physical host init, bootloader, or essential host configuration was changed.
No comparative init-system benchmarks were run, so this pass makes no claim
that Rynit is faster than Dinit or any other init system.
