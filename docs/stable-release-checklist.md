# Rynit stable release checklist

This checklist is the frozen scope for the first stable release. It records
only work that remained unfinished at the release freeze. Completed features
and prior validation are not reopened unless a reproducible failure appears.

## Frozen items

- [x] Implement bounded, opt-in cgroup v2 delegation for system services,
  including validation, lifecycle cleanup, documentation, and focused tests.
- [x] Produce a consistent `1.0.0` source/package release: update workspace and
  Artix package metadata, build every package and release binary, and record
  checksums and artifact locations.
- [x] Update release-facing documentation to describe the verified stable
  feature set and known compatibility/platform limits.
- [x] Validate the exact release packages in a disposable Artix VM under TCG:
  boot to serial login, exercise service management, verify graphical desktop
  readiness where the guest fixture supports it, check shutdown, and boot the
  preserved Dinit recovery entry. Keep all VM data on `$RYNIT_STORAGE`.

## Completion evidence

- Release package archives and SHA-256 manifest: `release/1.0.0/artix/x86_64/`.
- Portable x86_64 executables and SHA-256 manifest:
  `release/1.0.0/portable-x86_64/`.
- Release VM validation summaries and serial traces:
  `release/1.0.0/validation/`.
- Release notes: `docs/release-notes-1.0.0.md`.
- The VM image is a linked overlay at
  `vm/state/artix-rynit-1.0.0-release.qcow2` backed by
  `vm/state/artix.base.qcow2`; both remain on `$RYNIT_STORAGE`.

## Completed at freeze

- [x] The one final optimization pass was completed before this checklist was
  frozen. Do not start another optimization cycle.
- [x] Prior core correctness, supervision, migration, logging, isolation,
  activation, and Dinit recovery tests passed for the existing source snapshot.

## Explicit exclusions

- Competitive or performance benchmarking.
- GPU tests, GPU passthrough, or physical deployment.
- Optional compatibility or hardware work beyond the frozen release items.
- New scope after this checklist was created.
