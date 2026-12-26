# Read-only log archive recovery

## Scope

Exercise the persistent logger's failure and recovery path when its archive directory cannot accept writes. This is a functional reliability test, not a storage performance or physical power-loss test.

## Configuration

- Candidate image: `vm/state/artix.logging-readonly-r81.qcow2`
- Base image: `vm/state/artix.exec-reload-r80.qcow2`
- Guest: Artix Linux x86_64 under QEMU/KVM
- Archive: `/var/lib/rynit/log`, exposed through a read-only bind mount after stopping `rynlogd`
- Test: `python vm/lab.py --timeout 180 test logging --image vm/state/artix.logging-readonly-r81.qcow2`

## Results

- First boot emitted `RYNIT_LOG_READONLY_RECOVERY_VERIFIED` and `RYNIT_LOG_TEST_FIRST_COMPLETE`. The writer failed to restart while the archive was read-only; during the restart sequence, the guest test repeatedly called `rynctl list-units`, then removed the bind mount, reset the failed unit and restarted the writer successfully.
- Second boot emitted `RYNIT_LOG_TEST_SECOND_COMPLETE`; it read the retained prior-boot record, verified current-boot isolation, vacuumed history, and stopped the writer cleanly.
- Both guest runs reached `logging.target`, synced shutdown, remounted the root read-only, and exited QEMU with status 0 and no runner error.

Artifacts: `vm/state/artix.logging-readonly-r81-logging-{first,second}.{json,serial}`. The test uses a read-only filesystem view; full-disk exhaustion, storage endurance, and physical power-loss durability remain untested.
