# Artix full-root ENOSPC logging recovery (r120)

This is functional reliability evidence in a disposable QEMU/KVM guest, not a performance benchmark or a physical power-loss test.

## Configuration

- Guest: Artix Linux x86_64, 4 vCPUs, 4096 MiB RAM
- Base: `vm/state/artix.shutdown-interrupt-r116.qcow2`
- Base SHA-256: `6d3bc1c5d7da099f7fdba0f5e7d370c6d09e5f965252164bb82b458818563dbe`
- Test: `python vm/lab.py --timeout 600 test logging --image vm/state/artix.shutdown-interrupt-r116.qcow2`
- The harness installs the current host logging fixture in a setup boot, then runs first and second logging boots on a temporary QCOW2 overlay under the workspace on `/home`. The backing image stays on Games2; the overlay is deleted after the test.
- Raw serial logs: `vm/state/artix.shutdown-interrupt-r116-logging-fixture-setup.serial`, `vm/state/artix.shutdown-interrupt-r116-logging-first.serial`, and `vm/state/artix.shutdown-interrupt-r116-logging-second.serial`.

## Results

- The first boot filled the real guest root filesystem with bounded `fallocate` steps until allocation returned ENOSPC. `df` then reported zero available bytes.
- With root full, `rynctl list-units` returned within five seconds, `default.target` remained active, and a oneshot service started and reached active state. `rynlog` could read its record from PID 1's in-memory ring while persistent storage was exhausted.
- After unlinking the filler, the test restarted `rynlogd`, wrote `rynit-after-root-filesystem-recovery`, and verified that exactly one copy reached the persistent archive.
- The second boot read that recovery event from the preceding boot using `rynlog -b -1`, verified the boot ID, confirmed it was absent from the current boot, then vacuumed the archive.
- Both test boots reached `logging.target` and exited QEMU with status 0. Shutdown was orderly, root was read-only, and no managed mounts remained.
- The completion markers are `RYNIT_LOG_ROOT_FILESYSTEM_RECOVERY_VERIFIED`, `RYNIT_LOG_TEST_FIRST_COMPLETE`, and `RYNIT_LOG_TEST_SECOND_COMPLETE`.
- Host storage check after the run: `/home` retained 133 GB free; Games2 retained 1.8 GB free. The full-root write load stayed in the disposable overlay on `/home`.

## Scope and limitations

This verifies the tested guest filesystem, logger unit, and recovery sequence. It does not cover prolonged disk endurance, power loss, every filesystem, or physical deployment.
