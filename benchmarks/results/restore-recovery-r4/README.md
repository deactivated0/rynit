# Configuration changes during PID 1 recovery

Seven disposable Artix boots passed. The race trace covers insertion of an invalid service after preflight and failure after descriptor adoption. The recovered manager rejected the invalid directive on explicit reload, accepted reload after removal, preserved service PID 220 and start time 109, delivered one log marker and shut down with read-only root and zero managed mounts.

Early and late rollback, failed exec, normal re-execution, smoke and Dinit recovery passed once each. This test exercises one invalid unit. It does not establish resilience to all external file changes or loader failure.

Use the [replay instructions](../restore-recovery-r2/README.md) with restore-recovery-r4/packages and the seven-scenario runner. Test-only packages include fault injection.
