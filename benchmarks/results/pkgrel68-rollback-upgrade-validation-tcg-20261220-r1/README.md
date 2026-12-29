# Artix pkgrel 68 rollback and pkgrel 69 upgrade validation

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

The Artix guest accepted the seven-package downgrade from Rynit pkgrel 69 to
pkgrel 68 and then accepted the upgrade back to pkgrel 69. The pkgrel 68
image reached `smoke.target`, shut down without forced cleanup, remounted the
root read-only, left no managed mounts, and exited QEMU with status 0. The same
pkgrel 68 installation reached the Dinit recovery login with QEMU status 0.
After the upgrade, pkgrel 69 passed the current smoke suite and clean shutdown
with QEMU status 0.

The guest harness now recognizes both analyzer output formats: pkgrel 68's
memory/context-switch report and pkgrel 69's extended CPU/page-fault report.
This preserves the checks for new fields on pkgrel 69 while allowing rollback
testing on the older package.

All runs used QEMU TCG. They establish package lifecycle and boot functionality,
not comparative performance. No GPU test or passthrough ran, and no host
configuration was changed.

## Checks

- Downgrade transaction: seven packages changed from core pkgrel 69 to 68;
  QEMU returned 0 and QCOW2 integrity checks found no errors.
- pkgrel 68 Rynit smoke: reached `smoke.target`, clean unforced shutdown, root
  read-only, zero managed mounts, QEMU status 0.
- pkgrel 68 Dinit recovery: recovery login reached, QEMU status 0.
- Upgrade transaction: all seven packages returned to pkgrel 69; QEMU returned
  0 and QCOW2 integrity checks found no errors.
- pkgrel 69 Rynit smoke: reached `smoke.target`, clean unforced shutdown, root
  read-only, zero managed mounts, QEMU status 0. A second upgrade deployment
  used the updated version-aware harness and emitted
  `RYNIT_ANALYZER_OVERHEAD_COMPLETE` and `RYNIT_SMOKE_COMPLETE`.

## Artifacts

- pkgrel 68 rollback candidate
- pkgrel 69 upgraded candidate
- pkgrel 69 candidate with the updated smoke harness
- Rollback deployment log
- pkgrel 68 Rynit smoke report
- pkgrel 68 Dinit recovery report
- Upgrade deployment log
- pkgrel 69 Rynit smoke report
- Updated pkgrel 69 deployment log
- Updated pkgrel 69 Rynit smoke report

## SHA-256

| Artifact | SHA-256 |
| --- | --- |
| pkgrel 68 rollback candidate | `482e3d5de16a4c9af0b784d132a080ab5e82ec572e405377e9cffca12988e0ba` |
| pkgrel 69 upgraded candidate | `8cd5311bc834e2f48275e6c048f7664f8018caccdc923592e17648325d329381` |
| pkgrel 69 updated-harness candidate | `68a8a1a438fe71b7019f0b2d32b2cf632cf61ea5b30f449412c61b69a4c579c1` |
