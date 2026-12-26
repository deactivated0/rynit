# Persistent log archive torn-tail recovery: r73

## Configuration

- Artix Linux x86_64 KVM guest with a linked QCOW2 overlay and the installed Rynit logging package.
- Existing integration workload exercised live following, syslog forwarding, archive rotation, ring-overflow reporting, forced logger termination, restart recovery, previous-boot filtering, vacuum and clean shutdown.
- Added an on-guest archive fault: stop `rynlogd`, rename its closed current segment back to `.open`, append an incomplete record, restart the writer, and check that the invalid tail is removed while the valid record remains readable. A distinct post-recovery service record confirms the writer resumes exactly once.

## Results

The two-boot `python vm/lab.py --timeout 180 test logging --image vm/state/artix.logging-recovery-r73.qcow2` suite passed. Both boots reached `logging.target`, shut down without forced termination, synchronized the root filesystem read-only with no managed mounts remaining, and exited QEMU with status 0. The first serial log contains `RYNIT_LOG_TORN_TAIL_RECOVERED` and `RYNIT_LOG_TEST_FIRST_COMPLETE`; the second confirms previous-boot history and vacuum behavior.

This is a focused recovery test, not a long-duration storage endurance or physical power-loss test. It does not establish durability beyond the configured synchronization behavior.

## Raw evidence

- First-boot log test serial
- Second-boot log test serial
- Artix package set
