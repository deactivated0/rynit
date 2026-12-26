# Release-scope audit for Artix package 0.1.0-69

This audit records the changes and validation for the pkgrel 69 candidate.
The [r68 audit](release-scope-audit-r68.md) remains the detailed source-to-
interface inventory for unchanged features. This delta audit does not certify
full systemd compatibility, universal performance, or production readiness.

## Package and source basis

- Core packages: `rynit`, `rynit-tools`, and `rynit-services` `0.1.0-69`.
- Optional packages: `rynit-artix` `0.1.0-22`, `rynit-compat` `0.1.0-5`,
  `rynit-gaming` `0.1.0-23`, and `rynit-migrate` `0.1.0-7`.
- The full Artix build, package checks, TCG smoke, Dinit recovery, and package
  hashes are recorded in the [seven-package report](../benchmarks/results/artix-pkgrel69-full-candidate-tcg-20261220-r1/README.md).
- Fresh-base install, desktop and SDDM sessions, logging, unit semantics,
  migrations, and software-only gaming validation are recorded in the
  [fresh-base report](../benchmarks/results/artix-pkgrel69-fresh-base-desktop-tcg-20261220-r1/README.md).

## Verified delta from r68

The payload audit compares all seven pkgrel 68 and 69 archives while ignoring
`.PKGINFO`, `.BUILDINFO`, and `.MTREE` metadata:

- `rynit`: all 5 payload files are identical. The `usr/bin/rynit` SHA-256 is
  `79d67655d7a16a974f05593feb2b0391723a3d468d9854df07c9fc88d5a75d36` in both
  packages.
- `rynit-services`: all 16 files are identical.
- `rynit-artix`, `rynit-compat`, and `rynit-gaming`: all 37 files are
  identical across the three packages.
- `rynit-tools`: only `usr/bin/rynalyze` changed. `rynalyze overhead` now
  reports cumulative PID 1 user/system CPU time and minor/major page faults,
  in addition to memory and context-switch counters. Its procfs parser handles
  parentheses in command names and rejects malformed counters.
- `rynit-migrate`: only `usr/lib/rynit/rynit-migrate` changed. Dinit migration
  now maps named users with account-derived groups, resolves relative working
  directory/environment-file paths against the source service, and validates
  environment-file ownership, permissions, size, assignment syntax, and
  reserved variables. Unsupported numeric users and Dinit import directives
  are rejected explicitly.

Because PID 1 and service payloads are identical, prior boot comparisons
measure the same init executable and service set as pkgrel 69. This does not
replace missing current-source headless desktop comparisons against runit or
systemd.

## pkgrel 69 validation

- All seven packages built from the current workspace. Package checks emitted
  302 passing Rust tests and zero failures; shell completions passed.
- Fresh-base install completed the Artix desktop package transaction and
  `rynalyze verify` accepted 150 units and 125 ordering edges.
- Rynit smoke, Dinit recovery, authenticated headless Labwc/PipeWire sessions
  under Rynit and Dinit, SDDM autologin, and the SDDM greeter all passed with
  QEMU status 0.
- Persistent logging passed across two boots. Dinit and systemd migration
  scenarios and the native unit-semantics scenario passed.
- Gaming lifecycle, broker recovery, cgroup policy, cleanup, and synthetic CPU
  profile checks passed under TCG. They are not game-FPS or physical GPU
  results.
- The VM harness passes 142 tests, including report extraction when serial
  login text follows a JSON report. One earlier strict-parser failure and the
  initial missing Python migration-fixture dependency are retained; corrected
  reruns pass.
- Seven-package downgrade from pkgrel 69 to 68, Dinit recovery, upgrade back
  to pkgrel 69, and clean Rynit smoke shutdowns passed under TCG. The smoke
  fixture accepts the older analyzer output format while preserving the new
  CPU and page-fault checks for pkgrel 69. See the
  [rollback/upgrade report](../benchmarks/results/pkgrel68-rollback-upgrade-validation-tcg-20261220-r1/README.md).

All fresh-base guest timing used QEMU TCG and is functional evidence only. The
current process cannot access `/dev/kvm`; it is owned by root with mode `0660`,
and no host permission or configuration was changed. The 30-pair current-source
headless desktop comparisons against runit and systemd remain outstanding.
No GPU test or passthrough ran.

## Gate disposition

Gate 3 is closed for the documented pkgrel 69 package set. Gate 4 remains open
for current-source desktop comparison/profile coverage; TCG results do not
substitute for KVM measurements. Gate 5 remains open until the complete
release matrix and release freeze are finished. Physical deployment remains a
separate action and is not part of this audit.
