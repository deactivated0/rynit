# Artix rollback after service reconstruction

Six snapshot boots passed. Late failure trace shows PID 1 and the exec, simple, notify and adopted forking processes retained their identities. The three log probes and notification arrived once. The watchdog expired as expected. The timer moved from 3886 to 3875 ms during a 10 ms handoff and fired afterward.

Early restore failure, failed exec, ordinary re-execution and smoke also passed. All five Rynit boots shut down without force with read-only root and zero managed mounts. Dinit reached recovery login. The separate installation guest synced a writable root. Each scenario ran once. Configuration changes and crashes during restore remain outside this evidence.

Use the [replay instructions](../restore-recovery-r2/README.md) with the package directory changed to restore-recovery-r3/packages and the current six-scenario runner. These archives include test-only fault injection.
