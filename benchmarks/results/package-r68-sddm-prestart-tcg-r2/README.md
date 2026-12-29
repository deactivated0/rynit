# Artix SDDM packaging follow-up, TCG diagnostic

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This earlier run is retained as history. The current harness workflow was
rerun end to end in [r3](../package-r68-sddm-prestart-tcg-r3/README.md).

## Scope

This run validates the `rynit-artix 0.1.0-22` package change that creates
`/run/sddm` in the SDDM service's `ExecStartPre` and removes the global tmpfiles
rule. The prior rule referred to the optional `sddm` account even when SDDM
was absent. This is a packaging and boot-recovery check, not a boot-speed
comparison or production-readiness claim.

The disposable Artix guest used QEMU TCG, four vCPUs, and 4 GiB. The run did
not use KVM, a physical GPU, or GPU passthrough, and ran no game workload. The
helper binary was reused from the installed `rynit-artix 0.1.0-21` package
because its Rust source was unchanged;
the ordinary PKGBUILD path still compiles the helper from source. `makepkg`
ran the package `check()` function and `pacman -U` resolved runtime
dependencies. Dependency checking inside `makepkg` was explicitly skipped for
this focused rebuild (`--nodeps`), so this artifact is not a clean full
package build.

## Results

- `rynit-artix 0.1.0-22` built and installed in the disposable Artix guest.
- The installed package contains the SDDM service `ExecStartPre`, includes
  `coreutils`, and no longer contains `rynit-sddm.conf`.
- `rynalyze verify` passed with 150 units and 125 ordering edges.
- Rynit smoke passed with QEMU status 0, manager init 281 ms, target readiness
  974 ms, non-forced shutdown, root read-only, and zero managed mounts.
- Dinit recovery reached its serial login marker and QEMU exited 0.
- The one-package export filter copied and validated only `rynit-artix` using
  Python's tarfile reader; the host did not need `bsdtar`.

TCG timings are diagnostic only and are not included in performance results.
The test did not start SDDM itself, so it validates the packaged unit and
optional-account tmpfiles fix but not a live SDDM greeter session.

## Recovered artifacts

All artifacts are under `vm/state` on `$RYNIT_STORAGE`:

| Artifact | SHA-256 |
|---|---|
| `artix-sddm-prestart-r68-tcg-r2.qcow2` | `f7e33ee6c1e1b51f31b43e526f31d5b9d385b6c0efd994ed8ed19781998efa16` |
| `artix-sddm-prestart-r68-tcg-r2-deploy.serial` | `eb06a5c0517c762d0ebd2a595234b4e670eb21ad3f22b69af1063ec7ad941084` |
| `artix-sddm-prestart-r68-tcg-r2-deploy.json` | `e3138e7ceb1800af7c9e91081e02db90e17c7605077b2d8c56b43182bbfb765c` |
| `artix-sddm-prestart-r68-tcg-r2-export.serial` | `d3eeb7c005252bfb6e4748b5a47e33e839ddd801e327a0f225d90a28155f71fb` |
| `artix-sddm-prestart-r68-tcg-r2-export.json` | `bc3e408cd9625abde0ea59c16e9b6925fed5e3095e120392b8e3d66635505334` |
| `artix-sddm-prestart-r68-tcg-r2-smoke-test.serial` | `f18bef40abe5fb0748813f3225ed316348248d74dde4e3c127e577830d19e66c` |
| `artix-sddm-prestart-r68-tcg-r2-smoke-test.json` | `f10679bf5c70b7f00c6bae90da398099ec2911e773b268643560c53f749b732d` |
| `artix-sddm-prestart-r68-tcg-r2-dinit-test.serial` | `e14b29f9e0ab738914daa7306cc95d899c7dd19795b8d74bd78d814252a6cc08` |
| `artix-sddm-prestart-r68-tcg-r2-dinit-test.json` | `0cedd8b4cd0d474d3a3d79c291525ca674dda55799c724d483acb23d88b6250d` |
| `rynit-artix-0.1.0-22-x86_64.pkg.tar.zst` | `b42d3ad70ef6f6270f4b8c0d634ffa653cd48b1d475a2492b0d0985f1a377067` |

The report records two corrected harness issues: the guest needed DHCP before
installing its two package-check tools, and package export needed to filter to
the package rebuilt by this focused path. Neither failed attempt is counted as
a passing run.
