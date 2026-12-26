# Reload management commands: r74

## Implemented semantics

- `rynctl reload UNIT` sends `SIGHUP` to the active service's main process using its pidfd when available, with a PID fallback only when pidfd signaling is unavailable.
- `rynctl reload-or-restart UNIT` restarts an active unit and starts an inactive unit.
- The optional `systemctl` shim accepts and translates both commands.
- `ExecReload=` hooks are not implemented; `reload` therefore signals the main process and does not confirm that the application reloaded successfully.

## Results

The manager integration suite passed 22/22 tests, including checks that reload reaches the live process without changing its PID, reload-or-restart replaces an active service, and reload-or-restart starts an inactive service. The compatibility command translation test passed, and `cargo check --workspace` passed.

The packaged Artix VM `reload-lab.target` test passed with manager initialization at 863 ms and target readiness at 3,090 ms. It confirmed `is-active` returns status 3 for the stopped unit, completed orderly shutdown with a read-only root filesystem and zero managed mounts, and exited QEMU with status 0. The same package image booted its preserved Dinit recovery environment and reached the recovery console with QEMU status 0.

## Raw evidence

- System manager test JSON
- System manager serial log
- Dinit recovery JSON
- Dinit recovery serial log
- Artix package set
