# Rynit local control protocol R1

The system manager listens at `/run/rynit/control`. A user manager listens
at `$XDG_RUNTIME_DIR/rynit/control`. Both use Linux Unix domain
`SOCK_SEQPACKET` sockets with mode `0600`. The caller and manager each check
the other endpoint with `SO_PEERCRED`. The expected UID is 0 for the system
manager and the user manager's effective UID for user scope. Clients should
validate the private runtime directory before connecting to a user manager.

## Packets

Open one connection for each request. Send one UTF-8 packet containing
`R1\nCOMMAND\nARGUMENT`. Here `\n` is a single ASCII line feed. Commands
use lowercase ASCII letters and hyphens. The argument may be empty and
cannot contain control characters. The entire request is limited to 1,024
bytes. Use an empty argument for requests without operands. There is no
terminating newline after the argument.

The reply is one UTF-8 packet containing `R1\nCODE\nBODY`, with a decimal
exit code between 0 and 255 and a command-specific body. The maximum packet
size is 60 KiB. Code 0 is success. Codes 1 and 2 usually indicate an operation
failure and invalid syntax respectively. Unit lookups can return 4, and
status predicates can return 3 for an inactive unit. Interpret the code in
the context of the command. The body can contain newlines. Check for packet
truncation and reject unexpected versions in both directions.

A blocking lifecycle request can hold its connection until the job resolves.
A request with the corresponding `-nowait` verb returns after the manager
accepts it. Closing the connection abandons the reply. The lifecycle job
continues. `logs-wait` may hold a connection until its cursor changes.

For example, send `R1\nis-active\ndefault.target`. A matching active unit
returns `R1\n0\nactive\n`. The wire uses complete unit names. The CLI
handles shorthand names and aliases before sending requests.

## Commands and arguments

| Argument | Wire commands |
| --- | --- |
| Empty | `system-state`, `get-default`, `summary`, `summary-json`, `launch-mode`, `daemon-reload`, `daemon-reexec`, `poweroff`, `reboot`, `halt`, `exit`, `reset-failed` |
| Full unit name | `status`, `show`, `show-json`, `cat`, `dependencies`, `is-active`, `is-failed`, `is-enabled`, `start`, `stop`, `restart`, `reload`, `reload-or-restart`, `reset-failed`, `enable`, `disable`, `mask`, `unmask`, `set-default`, `isolate` |
| Full unit name, immediate acknowledgement | `start-nowait`, `stop-nowait`, `restart-nowait`, `reload-nowait`, `reload-or-restart-nowait` |
| Zero-based unit index | `list`, `list-files`, `list-sockets`, `list-timers`, `times`, `graph`, `boot-samples` |
| Space-separated log epoch and sequence | `logs-fetch`, `logs-wait` |
| Positional log filter | `logs`, `logs-json`, `logs-err`, `logs-err-json` |

`list` and `list-files` return up to 96 tab-separated rows containing the
unit name, state or enablement, and description. Socket and timer pages begin
with the next unit index on its own line, with zero indicating the last page.
Each subsequent row has the unit, state, triggered unit and listener address
or remaining milliseconds. A timer with no pending deadline returns `-`.
`graph` returns one tab-separated row containing the unit and its
prerequisites. `times` returns up to 96 rows with the unit, start and ready
times in milliseconds, phase and observed runtime in microseconds. The first
page starts with an `@` row containing manager initialization time, target
readiness time, target name and manager PID.

`boot-samples` is available when boot learning is enabled and the target
has reached readiness. Its header contains the epoch, target, CPU count,
startup job limit and next index, optionally followed by a storage job
limit. Rows contain the unit, hexadecimal unit fingerprint and startup time
in microseconds.

The positional log filter is `UNIT AFTER_SEQUENCE SINCE_UNIX_MS`. An empty
unit selects all units. Omitted numeric fields default to zero. These
commands return up to 24 records. The cursor commands support paginated
streaming and report lost lines explicitly. See the [log format](logging.md#version-1-formats).

System power operations and `daemon-reexec` require the system manager.
`exit` is a user-manager operation. Applications that need CLI formatting
or option compatibility should call the [documented CLI](rynctl.md).
