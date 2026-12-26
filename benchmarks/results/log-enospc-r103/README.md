# Artix persistent logger ENOSPC recovery

This is functional storage-failure evidence. It is not a disk endurance or physical power-loss durability test.

## Configuration

- Candidate: `vm/state/artix.logging-enospc-r103.qcow2` (linked QCOW2; retain its backing images)
- Base for the final deployment: `vm/state/artix.logging-enospc-r102.qcow2`
- Guest: Artix Linux x86_64, QEMU/KVM, host CPU passthrough, 4 vCPUs, 4096 MiB
- Archive under test: `/var/lib/rynit/log`, temporarily backed by a private 4 MiB tmpfs with 64 inodes
- Test command: `python vm/lab.py --timeout 300 test logging --image vm/state/artix.logging-enospc-r103.qcow2`
- The guest uses a temporary `Restart=no` override for `rynlogd` during the ENOSPC phase, then removes it and reloads the packaged unit. The archive is restored before shutdown; the VM root filesystem is not filled.

## Results

- Both first and second logging boots reached `logging.target`, ran their completion markers, and exited QEMU with status 0.
- The first boot filled the isolated tmpfs; `dd` reported `No space left on device` and the test verified zero available KiB.
- After twelve log-burst service runs, `rynlogd` entered `failed` with its worker result, while `rynctl list-units` still returned successfully. The test then restored the original archive, restarted `rynlogd`, and verified exactly one `rynit-after-enospc-recovery` record was persisted.
- The second boot read previous-boot logs, vacuumed the retained archive, and completed the existing cross-boot logging checks.
- Both guest shutdowns were orderly: no forced shutdown, root remounted read-only, and zero managed mounts remained.
- This confirms the logger fails boundedly when its archive is full and resumes after storage is restored. It does not prove behavior during full exhaustion of the system root filesystem.

## Iteration history

The failed VM artifacts were retained rather than omitted. Early attempts exposed test-fixture issues: an exhausted restart budget from the preceding restart-storm case; an insecure default tmpfs mode; a `df` option combination unsupported by GNU coreutils; an over-specific expectation that the error text appear in the status tail; and a completion marker joined to the getty prompt. The final r103 run fixes those fixture and assertion issues. Earlier artifacts are `artix.logging-enospc-r94` through `artix.logging-enospc-r102` and their `*-logging-first.serial` / JSON reports.

## Artifacts

- Candidate deployment: `vm/state/artix.logging-enospc-r103-deploy.serial`
- First boot: `vm/state/artix.logging-enospc-r103-logging-first.{serial,json}`
- Second boot: `vm/state/artix.logging-enospc-r103-logging-second.{serial,json}`
