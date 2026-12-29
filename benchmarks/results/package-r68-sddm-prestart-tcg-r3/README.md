# Artix SDDM packaging follow-up, TCG diagnostic

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Scope and method

This run validates the `rynit-artix 0.1.0-22` change that creates
`/run/sddm` in the SDDM service's `ExecStartPre` and removes the global
tmpfiles rule that referred to the optional `sddm` account. It also exercises
the new Artix-only package rebuild and selective export paths in the VM lab.

The disposable Artix guest used QEMU TCG with four vCPUs and 4 GiB. It did not
use KVM or a physical GPU, GPU passthrough, or a game workload. The helper
binary was reused from installed `rynit-artix 0.1.0-21` because its Rust
source was unchanged. The regular PKGBUILD path still compiles the helper from
source. `makepkg` ran `check()` with `--nodeps`; that skips makepkg's dependency
check. `pacman -U` did resolve the new package's runtime dependencies. This is
not a clean full package-set build or a performance sample.

## Results

- The current package-only rebuild path derived the old and new package
  revisions from the PKGBUILD, then built and installed `rynit-artix
  0.1.0-22` in the disposable guest.
- The package contains the SDDM `ExecStartPre`, includes `coreutils`, and
  omits `rynit-sddm.conf`.
- `rynalyze verify` passed: 150 units and 125 ordering edges.
- Rynit smoke passed. Manager init was 471 ms and target readiness was 964 ms
  under TCG. Shutdown was non-forced; root was read-only; zero managed mounts
  remained; QEMU exited 0.
- Dinit recovery reached the serial login marker and QEMU exited 0.
- Selective export copied and validated `rynit-artix` only. Python's tarfile
  read the package metadata, so the host did not need `bsdtar`.

This did not start SDDM itself, so it verifies the installed package contents,
unit syntax, package upgrade, Rynit boot, and Dinit recovery, but not a live
SDDM greeter session. TCG timings are diagnostic only.

## Recovered artifacts

All artifacts are under `vm/state` on `$RYNIT_STORAGE`:

| Artifact | SHA-256 |
|---|---|
| `artix-sddm-prestart-r68-tcg-r3.qcow2` | `23c4dd9ad1a78a4a1b471fa3ae8e2fb0f7479e764aea166fa0405eb5cf89d55b` |
| `artix-sddm-prestart-r68-tcg-r3-deploy.serial` | `dbecb56ebe7a48c88e7d8de8612b6d4fa0786028767b602caecc803cfeedb02f` |
| `artix-sddm-prestart-r68-tcg-r3-deploy.json` | `a90fe12edfd5698e278a603ebb95d1e265049cf4f9e305cce31f51d33e2df4e0` |
| `artix-sddm-prestart-r68-tcg-r3-export.serial` | `f9bd6134675aa1b2eb045e2026a78c91e18aa4187edde636db8b0e4c4dc4588f` |
| `artix-sddm-prestart-r68-tcg-r3-export.json` | `4aaf3bb3349cdaa2500b3f648b99b389eac45d2ea724006b6f5454c7dded4ca1` |
| `artix-sddm-prestart-r68-tcg-r3-smoke-test.serial` | `5b9d4e6c85a79652169952800ad94b4e2049567bdcf0d6d5f60c496b08d99b43` |
| `artix-sddm-prestart-r68-tcg-r3-smoke-test.json` | `9e0aee3db619c831db69ffb47dbfe5568057c661a1dfd6dab044634eb6fa9f22` |
| `artix-sddm-prestart-r68-tcg-r3-dinit-test.serial` | `7e0694eef5407ac1410da0fb9dbf9516c822a05adb397d7307b25441d593f473` |
| `artix-sddm-prestart-r68-tcg-r3-dinit-test.json` | `3c646c0aab050e4db40ece0869d9b500376dcdc0e692150c43e4e3bd46b1572e` |
| `rynit-artix-0.1.0-22-x86_64.pkg.tar.zst` | `a4a1fd7c0dc4969b036f780c1bbaa5e7d429feba5ee889b16fbdbb53720bcd21` |

The earlier package-only attempts exposed two harness issues: DHCP was
missing before package-tool installation, then the initial export tried to
copy every installed Rynit package instead of only the package rebuilt by
this path. Both failures were corrected; neither is counted as a pass here.
