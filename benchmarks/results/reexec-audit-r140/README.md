# Artix debug descriptor-audit path coverage (r140/r141)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This report records debug-only descriptor-manifest audits while the system manager exercised selected Artix PID 1 paths. It is evidence about runtime descriptor inventory checks, not evidence that PID 1 re-execution works: Rynit still has no lifecycle snapshot or exec handoff (`rynctl daemon-reexec` remains unsupported).

## Build and guest

The `rynit 0.1.0-53` package set was built inside the Artix guest with release debug assertions enabled, then installed in the guest. That build setting enables the manager's event-loop descriptor audit. r140 is a QCOW2 overlay of `artix.integration-r136.qcow2`; r141 is a linked update overlay used for the smoke and Dinit recovery run. The VM scripts ran QEMU with the project's Artix lab configuration. `image-info.json` records the r140 backing filename and virtual size. The temporary VM images are not included in this evidence directory because they are large, linked overlays.

The r140 package build completed with QEMU status 0. Its in-guest Cargo test suite completed before package installation. The r141 deployment updated the missing-executable smoke fixture to explicitly use `Type=exec`, so that test checks synchronous exec failure under the now-correct distinction between `Type=simple` and `Type=exec`.

## Runtime paths exercised

Each result below reached the lab's explicit completion marker and exited QEMU with status 0.

| Guest run | PID 1 path exercised | Shutdown result |
| --- | --- | --- |
| r140 `luks-test` | LUKS mapping, swap, mount workers and cleanup | Not forced; root read-only; 0 managed mounts left |
| r140 `activation-test` | timer and path activation | Not forced; root read-only; 0 managed mounts left |
| r140 `socket-test` | socket activation | Not forced; root read-only; 0 managed mounts left |
| r140 `automount-test` | autofs automount lifecycle | Not forced; root read-only; 0 managed mounts left |
| r141 `smoke-test` | Full system PID 1 smoke, including cgroup/resource-limit cases | Not forced; root read-only; 0 managed mounts left |
| r141 `dinit-test` | Boot the preserved Dinit recovery environment | Reached `DINIT_RECOVERY_READY` |

The JSON reports and serial console logs are kept beside this README. `source-hashes.txt` records the relevant source and documentation hashes; `package-hashes.txt` records all built packages. The temporary r140/r141 overlays and their backing image were later removed from `/tmp`, so the image bytes cannot now be independently re-hashed from this checkout. `image-info.json` preserves the r140 format, virtual size, and backing filename, but not a cryptographic image hash; the preserved serial and JSON logs remain the primary runtime evidence.

## Limits

The debug audit round-trips the manager's current descriptor inventory through the bounded manifest codec during event-loop processing. These runs improve coverage for system-manager cgroup, storage, activation and shutdown states. They do not prove that all descriptor owners are enumerated, that every rare error branch was visited, or that a serialized manager can be safely restored. Live service pidfd transfer, descriptor ownership validation across `execve`, snapshot validation, quiescence, rollback after exec failure and unchanged-PID-1 continuity still require implementation and dedicated tests. No performance or competitive-init claim follows from these functional runs.
