# Rynit 0.1.0-68 package install and TCG validation

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Date: 2026-12-20  
Host data root: `$RYNIT_WORKSPACE`  
VM state root: `$RYNIT_WORKSPACE/vm/state`

## Scope

This checkpoint validates the retained seven-package Artix build in a disposable linked QCOW2 overlay. It is a functional packaging and boot check under QEMU TCG. It is not a performance comparison, KVM result, graphics test, GPU test, or release certification.

## Changes exercised

- Package preflight reads the bounded `.PKGINFO` member with Python `tarfile`; Python versions without zstd tar support can fall back to `bsdtar`. This host has Python 3.14 and no `bsdtar`.
- Deployment staging skips directory entries and excludes display-manager re-exec fixtures unless the re-exec test is explicitly enabled. The full Artix package supplies `artix-session.target`, so the older conditional alone did not suppress those fixtures.
- Tests cover real zstd `.PKGINFO` extraction and the standard versus re-exec fixture staging paths.

## Validation

Commands were run from `$RYNIT_WORKSPACE`:

```text
python3 -m unittest test_lab.PackageDeployTests   # from vm/: 14 passed
PYTHONPATH=vm python3 -m unittest vm.test_lab      # 127 passed after gaming-test updates
RYNIT_LAB_ACCEL=tcg python3 vm/lab.py --timeout 240 --cpus 4 --memory 4096 deploy --install-packages vm/state/tmp/ryntr68-core-packages-validation --base vm/state/artix.rynit.qcow2 --output vm/state/artix-core-r68-stage-tcg-r2.qcow2 --linked
RYNIT_LAB_ACCEL=tcg python3 vm/lab.py --timeout 300 --cpus 4 --memory 4096 deploy --install-packages vm/state/packages/artix-execstop-r3 --base vm/state/artix.rynit.qcow2 --output vm/state/artix-full-r68-stage-tcg-r2.qcow2 --linked
RYNIT_LAB_ACCEL=tcg python3 vm/lab.py --timeout 240 --cpus 4 --memory 4096 test smoke --image vm/state/artix-full-r68-stage-tcg-r2.qcow2
RYNIT_LAB_ACCEL=tcg python3 vm/lab.py --timeout 240 --cpus 4 --memory 4096 test dinit --image vm/state/artix-full-r68-stage-tcg-r2.qcow2
```

The 14 focused deployment tests passed. The full VM harness now passes 127 tests when invoked at repository root; an initial invocation from `vm/` had one path error because a test creates a temporary directory at repository-relative `vm/state`.

The core-only install passed. The full seven-package install (`rynit`, `rynit-tools`, `rynit-services`, `rynit-artix`, `rynit-compat`, `rynit-migrate`, and `rynit-gaming`) passed `rynalyze verify`, and its QCOW2 check reported no errors. One earlier disposable attempt failed verification because standard staging included `display-manager-reexec-*` units without their `reexec-*` dependencies; staging now omits those units outside the explicit re-exec run, and the retry passed. The package transaction also logged an optional SDDM tmpfiles warning because this base image does not install the `sddm` account; it did not prevent package install or Rynit boot. SDDM is an optional package integration and was not tested in this run.

The full image's Rynit smoke reached `smoke.target`, emitted `RYNIT_READY` on the same serial line as the login prompt, and shut down with `forced=false`, a read-only root, zero managed mounts, and QEMU status 0. The Dinit recovery test emitted `DINIT_RECOVERY_READY` and exited QEMU 0. The TCG elapsed times are diagnostic only and must not be compared to the KVM benchmark matrix.

The optional gaming broker test also passed on a linked overlay of the full image. Its setup installs Python only in the disposable VM because the test harness uses it for bounded counters and local-socket probes; Rynit gaming has no Python runtime dependency. The test verifies broker crash recovery, nonblocking partial clients, 30 PID 1 idle pairs, cgroup CPU/I/O/memory policy, affinity, OOM containment, process-tree cleanup, GameMode composition, 120 launcher-overhead pairs, and 30 balanced/performance synthetic CPU profile pairs. Since this boot used TCG, each synthetic CPU profile used four samples and the JSON report marks the results `tcg-functional` and non-comparable. The KVM path retains 120 samples per profile. The gaming test ended with `RYNIT_GAMING_TEST_COMPLETE`, a non-forced read-only-root shutdown, zero managed mounts, and QEMU status 0. It did not render a game, run a GPU test, use passthrough, or establish FPS.

Preliminary gaming attempts exposed the missing Python and missing DHCP setup, then the full 120-sample TCG run ended before the test completion marker. None is counted as a pass. Their disposable overlays are retained at `vm/state/gaming-test-7z8xw5rm`, `vm/state/gaming-test-l2plas__`, and `vm/state/gaming-test-0963qcz5`; the stable serial filenames were overwritten by the final run, so the final serial/JSON pair below is the retained evidence.

A repeat `--build-in-guest` run was started after these checks. It spent several minutes installing 64 build dependencies and entered Cargo compilation under TCG. That unchanged Rust source had already passed the in-guest package check (253 tests) in the immediately preceding build attempts; those attempts failed later in deployment, which is now covered by the successful full-package install and boot above. The duplicate compile was therefore interrupted. Its serial trace is preserved as `vm/state/artix-current-source-tcg-execreload-r3-deploy.serial` (SHA-256 `a498b7716dcf6208625d98bcfd80d1ab79cfe42dbfda5a6cfd23e5194002069c`). The temporary overlay was removed by the harness, no completed image came from this interrupted run, and the base image remains unchanged.

## Images and trace hashes

All paths below are under `$RYNIT_WORKSPACE`:

| Artifact | SHA-256 |
| --- | --- |
| `vm/state/artix-core-r68-stage-tcg-r2.qcow2` | `69767c6b65fd2e970d7abe9450cfa6573d5313c6d0bc6430019518bbd756b675` |
| `vm/state/artix-full-r68-stage-tcg-r2.qcow2` | `c0072c1603d7cd0d50902aca0a796db1446903c4f1e14cdc7b916852cedad69d` |
| `vm/state/artix-full-r68-stage-tcg-r2-smoke-test.serial` | `36b5d14afbe8e1361eab1dddf1f0122cdcd4f37b3ac1c3039c004a46d0e62c4b` |
| `vm/state/artix-full-r68-stage-tcg-r2-dinit-test.serial` | `e439aa007e17c2dc2385d440e3a736282c3e43b0e132c25d6d58faad3bb2ef5d` |
| `vm/state/artix-full-r68-stage-tcg-r2-gaming-test.serial` | `bbda5f85c7ccce9685f7bdf5e05f84fb1a219cbed54d71231795045345099628` |
| `vm/state/artix-full-r68-stage-tcg-r2-gaming-test.json` | `a04f19182e15b3f308a609b8af583f8818d851d4825cd159fada7efb44f09d90` |
| `vm/state/artix-full-r68-stage-tcg-r2-gaming-setup.serial` | `044372e17be53d9775ba4bd0961588a04d2ab882d7ac6669452aa20eab119bb0` |

No GPU test or passthrough was run. No host boot or init configuration was changed.
