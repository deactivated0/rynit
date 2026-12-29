# Artix pkgrel 69 full package candidate

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

The current workspace built the complete seven-package Artix set in a
disposable guest. The core packages are `rynit`, `rynit-tools`, and
`rynit-services` `0.1.0-69`; the optional Artix, compatibility, gaming, and
migration packages were also rebuilt from the same source snapshot. Their
package versions remain `rynit-artix 0.1.0-22`, `rynit-compat 0.1.0-5`,
`rynit-gaming 0.1.0-23`, and `rynit-migrate 0.1.0-7`.

The package check emitted 302 passing Rust tests and no failures, plus
successful shell-completion checks. `rynalyze verify` accepted 150 units and
125 ordering edges. The installed candidate passed the Rynit smoke, including
the new analyzer overhead marker, then shut down cleanly. It also booted
through Dinit recovery to the login prompt. Both boots exited QEMU with status
0, and the deploy log reports a clean QCOW2 check.

This was QEMU TCG with 4 vCPUs and 4 GiB RAM, so these timings are functional
diagnostics only. They are not competitive performance results. No GPU test or
passthrough ran, and no host boot configuration was changed. The KVM device
was inaccessible to this session, leaving fresh comparative desktop
benchmarks blocked.

## Checks

- Seven split packages built and exported from the current source snapshot.
- Package checks: 302 passed, zero failed; shell completion checks passed.
- `rynalyze verify`: 150 units, 125 ordering edges.
- Rynit smoke: `smoke.target` ready; `RYNIT_ANALYZER_OVERHEAD_COMPLETE`
  appeared; shutdown was unforced, root was read-only, no managed mounts
  remained, and QEMU exited 0.
- Dinit recovery: `DINIT_RECOVERY_READY` and the console login prompt
  appeared; QEMU exited 0.
- QCOW2 check: no errors found.
- The same seven-package set was installed on the pristine minimal Artix base
  and passed headless desktop login/logout under Rynit and Dinit. See the
  [fresh-base desktop validation report](../artix-pkgrel69-fresh-base-desktop-tcg-20261220-r1/README.md).

## Runtime payload comparison with r68

I extracted both seven-package sets and compared payload paths, file hashes,
and symlink targets while excluding Arch package metadata. The Rynit package
had 5/5 identical payload files, `rynit-services` 16/16, `rynit-artix` 29/29,
`rynit-compat` 4/4, and `rynit-gaming` 4/4. In `rynit-tools`, only
`usr/bin/rynalyze` changed. In `rynit-migrate`, only
`usr/lib/rynit/rynit-migrate` changed. The current `usr/bin/rynit` SHA-256 is
`79d67655d7a16a974f05593feb2b0391723a3d468d9854df07c9fc88d5a75d36`, identical
to package `0.1.0-68`.

This establishes that the existing boot comparisons still use the same PID 1
executable and service payload as pkgrel 69. The missing current-source
headless desktop comparison against runit and systemd remains open; this
payload audit does not create those samples.

## Artifacts

- Artix QCOW2 candidate
- All seven package archives
- Deployment output
- Deployment serial trace
- Rynit smoke trace
- Dinit recovery trace

### SHA-256

| Artifact | SHA-256 |
| --- | --- |
| Artix QCOW2 candidate | `c02cca3480fb2d212769341ecc0d5f94d64d569e788dce27599de7e3d3367f12` |
| `rynit-0.1.0-69-x86_64.pkg.tar.zst` | `6b1f4a1208f0c97748c310bf19eb98c824f4605b9c2b35cba6e0ad60bd2540a0` |
| `rynit-artix-0.1.0-22-x86_64.pkg.tar.zst` | `4cdc3bdcb615dc0fb5db6e6efd969995393ad5cb0c56119ecef21fad8f20a427` |
| `rynit-compat-0.1.0-5-x86_64.pkg.tar.zst` | `51474d19780d329c285c9fb1a988bc5356636dc77ae2b62b5a11622b82bb4315` |
| `rynit-gaming-0.1.0-23-x86_64.pkg.tar.zst` | `0c6896cf27157c13ac8196e3eaa8e40355e9c3372a3d55391d901e8e08c86136` |
| `rynit-migrate-0.1.0-7-x86_64.pkg.tar.zst` | `6a26b34e6498b4de43d23a219600175b38252f989298ecafc9c26c7169676a00` |
| `rynit-services-0.1.0-69-x86_64.pkg.tar.zst` | `d007249db04dbfb7ee47bb41f393c8b87aa31ad75d01c8d3c71b90baa1840732` |
| `rynit-tools-0.1.0-69-x86_64.pkg.tar.zst` | `63dad0d082ef3eea73fe171d7091de07dbfbd71ea17e3fe2dd3eeb9f55df6375` |
