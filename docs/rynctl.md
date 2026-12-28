# rynctl command reference

`rynctl` is the native Rynit service manager client. It makes one authenticated
request to the selected manager for each operation; it does not poll PID 1.
System scope is the default. Use `--user` to address the current user's
separate service manager.

```text
rynctl [--system|--user] [OPTIONS] COMMAND [UNIT]
```

Unit names may omit `.service` when the name is unambiguous. The manager returns
the operation's exit status to the command line. Invalid command syntax and
unsupported options return status 2; manager and IPC errors return a nonzero
status with a diagnostic.

## Service lifecycle

| Command | Behavior |
| --- | --- |
| `start UNIT` | Start a unit and its required dependencies, then wait for the configured readiness condition. |
| `stop UNIT` | Stop a unit and wait for its supervised processes to drain. |
| `restart UNIT` | Stop and start the unit. |
| `reload UNIT` | Run `ExecReload=` when configured; otherwise send the compatibility SIGHUP action. |
| `reload-or-restart UNIT` | Reload an active unit when it has `ExecReload=`; otherwise restart it, or start it when inactive. |
| `reset-failed [UNIT]` | Clear one unit's or all units' failure state and retry budget. |
| `enable UNIT` / `disable UNIT` | Add or remove the unit from its configured default target. |
| `enable --now UNIT` / `disable --now UNIT` | Change boot enablement and start or stop the unit in this session. |
| `mask UNIT` / `unmask UNIT` | Block or restore activation through a local mask. |

`--no-block` returns after the start, stop, restart, or reload request is
accepted. It does not change the eventual job result. Dependencies and service
readiness still determine whether a blocking start succeeds.

## Inspection and configuration

- `status` shows manager readiness, active units, failed units, and process and
  cgroup totals. `status UNIT` shows the selected unit, its state, process and
  resource information, startup duration, restart count, and failure details.
- `is-active UNIT`, `is-failed UNIT`, `is-enabled UNIT`, and
  `is-system-running` are intended for scripts and return a status that can be
  tested by the calling shell.
- `list-units`, `list-unit-files`, `list-dependencies [UNIT]`, `list-sockets`,
  and `list-timers` inspect loaded units, enablement, dependency relationships,
  and event activation.
- `show UNIT` prints machine-readable properties as key/value lines.
  `show --json UNIT` returns JSON. `status --json` returns a manager summary or
  unit properties.
- `cat UNIT` prints the selected unit file. `cat --redact UNIT` replaces
  inline `Environment=` values with `[REDACTED]` before writing the output.
  It does not inspect command arguments or other directives for secrets.
  `edit UNIT` opens a checked local copy with `VISUAL`, `EDITOR`, or `vi`, then
  reloads the graph after a successful edit.
- `daemon-reload` validates configuration transactionally. A rejected edit
  leaves the active graph in place. `daemon-reexec` safely re-executes PID 1
  for the supported handoff state.
- `get-default`, `set-default TARGET`, and `isolate TARGET` inspect or change
  the next default and the active target. `rescue` and `emergency` select the
  packaged recovery targets.

## Shutdown and power management

`reboot`, `poweroff`, and `halt` request orderly system shutdown. `suspend` and
`hibernate` use the installed session power manager. `exit` stops a user
manager; system scope does not offer an interactive-shell exit operation.

## Options

| Option | Use |
| --- | --- |
| `--system`, `--user` | Select the system or current user's manager. |
| `--all`, `--failed` | Include inactive or failed units in supported listings. |
| `--type=TYPE` | Filter by `service`, `target`, `timer`, `path`, `socket`, `mount`, `automount`, `swap`, or `crypt`. |
| `--state=STATE` | Filter listings by a manager unit state. |
| `--no-pager`, `--full` | Accepted for systemctl-style script compatibility; Rynit writes directly to the caller's terminal. |
| `--quiet` | Suppress successful command output. |
| `--no-block` | Return after accepting a supported lifecycle request. |
| `--now` | Start after `enable`, or stop after `disable`. |
| `--json` | Request JSON for `status`, `show`, and list commands. |
| `--redact` | For `cat` only, replace inline `Environment=` values before displaying the unit. |

Options that do not apply to the selected command return an error instead of
being silently ignored. `--no-pager` and `--full` are accepted without
changing output because Rynit has no pager layer.

## Optional helpers

When `rynit-migrate` is installed, `rynctl migrate dinit` and
`rynctl migrate systemd` stage supported unit files for review. Add
`--dry-run` to inspect conversion without publishing the staging directory.
Unsupported directives are reported and stop the conversion.

When `rynit-gaming` is installed, `rynctl gaming` forwards the documented
`on`, `off`, `status`, `run`, and `profile` commands to the optional cgroup
workload broker. It is inactive unless explicitly enabled or used for a game
launch.

The optional `rynit-compat` package installs a separate `systemctl` translator
under `/usr/lib/rynit/compat/`. It is not a full systemd implementation, does
not provide the systemd manager D-Bus API, and does not replace `/usr/bin/systemctl`.

The translator forwards this fixed 36-command subset:

| Category | Commands |
| --- | --- |
| Lifecycle and enablement | `status`, `start`, `stop`, `restart`, `reload`, `reload-or-restart`, `enable`, `disable`, `reset-failed`, `mask`, `unmask` |
| State checks | `is-active`, `is-enabled`, `is-failed`, `is-system-running` |
| Listing and inspection | `list-units`, `list-unit-files`, `list-dependencies`, `list-sockets`, `list-timers`, `show`, `cat`, `edit` |
| Manager and targets | `daemon-reload`, `daemon-reexec`, `get-default`, `set-default`, `isolate`, `rescue`, `emergency` |
| Power and session | `reboot`, `poweroff`, `halt`, `suspend`, `hibernate`, `exit` |

It accepts `--system`, `--user`, `--all`/`-a`, `--failed`, `--no-pager`,
`--no-block`, `--quiet`/`-q`, `--now`, `--full`, `--json`, `--type`, and
`--state`. Output selection accepts `--output=json`, `--output json`,
`-ojson`, or `-o=json`; table output accepts `--output=table`,
`--output table`, `-otable`, `-o=table`, or `-o table`. Rynit adds `--json` as
an alias and the user-manager-only `exit` operation; those are Rynit
extensions. Unsupported commands, options, and output formats return status 2
with a diagnostic.
