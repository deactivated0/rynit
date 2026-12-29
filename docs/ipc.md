# Rynit local control protocol R1

This document specifies the version R1 manager control socket. It is the
wire contract used by `rynctl`, `rynlog`, and other local clients. The
manager does not require a Rynit library in the client.

## Socket and peer authentication

The system manager listens at `/run/rynit/control`. A user manager listens at
`$XDG_RUNTIME_DIR/rynit/control`. Both are Linux Unix-domain
`SOCK_SEQPACKET` sockets with socket mode `0600`. The runtime directory for a
user manager must be an absolute, user-owned directory with no group or other
permissions.

The manager checks the connecting client's kernel-provided `SO_PEERCRED` UID:
it must be 0 for the system manager or the manager owner's UID for a user
manager. The client checks the server UID against the same expected UID.
Clients must not trust a socket path alone as authentication.

The manager tracks at most 32 live request slots, including requests waiting
for a service job and `logs-wait` connections. A newly accepted client that
arrives at capacity receives code 1 with `manager IPC is busy\n`. At most eight
of the 32 slots can be waiting for a new log record; an additional long-poll
request receives code 1 with `too many log followers\n`.

## Packet framing

Open a connection for one request and send exactly one UTF-8 packet:

```text
R1\nCOMMAND\nARGUMENT
```

The displayed `\n` is one ASCII line-feed byte. There is no final line feed
after `ARGUMENT`. `COMMAND` is nonempty and contains only lowercase ASCII
letters and hyphens. `ARGUMENT` may be empty and must not contain control
characters. The complete request, including framing, is at most 1,024 bytes.
The manager rejects malformed UTF-8, unsupported versions, invalid command
characters, control characters in the argument, and oversized packets.

The response is one UTF-8 packet:

```text
R1\nCODE\nBODY
```

`CODE` is an unsigned decimal integer from 0 through 255. `BODY` is
command-specific UTF-8 and may be empty or contain line feeds. A response
packet is at most 60 KiB. If a generated body is too large, the manager
returns code 1 and the body `response too large; select a unit or use a
listing cursor\n`. Clients must detect packet truncation and reject an
unexpected protocol version rather than parsing a partial body.

For example, the request `R1\nis-active\nnginx.service` returns
`R1\n0\nactive\n` when that unit is active.

One connection carries one request and one response. A client can abandon a
pending request by closing its connection; this does not cancel a service
job already accepted by the manager.

## Exit codes

The code is part of each command's result, not a replacement for reading its
body. The manager currently uses these values:

| Code | Meaning |
| ---: | --- |
| `0` | Completed successfully, or accepted where the command is explicitly asynchronous. |
| `1` | Operation rejected or failed, job failed, system-only operation called on a user manager, or enabled-state predicate is false. |
| `2` | Malformed request, unsupported command, invalid argument, or invalid cursor. |
| `3` | `status` or `is-active` found a unit that is not active. |
| `4` | Requested unit name does not resolve in the manager's loaded graph. |

`is-failed` returns 0 when the unit is failed and 1 otherwise. `is-enabled`
returns 0 only for `enabled`; it returns 1 for both `disabled` and `masked`.
Other failures generally use code 1. The operation-specific sections below
describe exceptions and response bodies.

## Commands and arguments

Use complete unit names on the wire, including suffixes such as
`nginx.service`. The CLI may resolve shorthand names and aliases before
sending a request.

| Argument | Commands |
| --- | --- |
| Empty | `system-state`, `get-default`, `summary`, `summary-json`, `launch-mode`, `daemon-reload`, `daemon-reexec`, `poweroff`, `reboot`, `halt` |
| Empty, user manager only | `exit` |
| Empty or full unit name | `reset-failed` (empty clears all failed units) |
| Full unit name | `status`, `show`, `show-json`, `cat`, `dependencies`, `is-active`, `is-failed`, `is-enabled`, `start`, `stop`, `restart`, `reload`, `reload-or-restart`, `enable`, `disable`, `mask`, `unmask`, `set-default`, `isolate`, `reset-failed` |
| Full unit name, immediate acknowledgement | `start-nowait`, `stop-nowait`, `restart-nowait`, `reload-nowait`, `reload-or-restart-nowait` |
| Zero-based graph-unit index | `list`, `list-files`, `list-sockets`, `list-timers`, `times`, `graph`, `boot-samples` |
| `EPOCH SEQUENCE` | `logs-fetch`, `logs-wait` |
| `UNIT [AFTER_SEQUENCE [SINCE_UNIX_MS]]` | `logs`, `logs-json`, `logs-err`, `logs-err-json` |

`logs` filter numbers are unsigned decimal. An empty `UNIT` selects all
units; for example, the argument ` 0 0` selects all records. Omitted numeric
fields default to zero. Extra fields or malformed numbers return code 2. A
nonempty unit filter that does not resolve returns code 4.

## State and summary replies

`system-state` returns one state line: `running`, `starting`, `degraded`, or
`stopping`. Its code is 0 only for `running`, and 1 for the other states.
`get-default` returns the configured default target name and a line feed;
when no explicit default is stored, it returns `default.target`.
`launch-mode` returns `sync\n` or `async\n`.

`summary` is human-readable text. For scripts, use `summary-json`, whose body
is one JSON object followed by a line feed. Its current fields are:

| Field | JSON type | Meaning |
| --- | --- | --- |
| `default_target` | string | Current target unit name. |
| `active_state` | string | Current phase of that target. |
| `system_state` | string | `running`, `starting`, `degraded`, or `stopping`. |
| `scheduling_policy` | string | Effective startup scheduling policy. |
| `cgroup_mode` | string | `v2` or `unavailable`. |
| `manager_initialization_ms` | integer | Manager initialization duration in milliseconds. |
| `trained_estimates` | integer | Number of learned unit estimates used by scheduling. |
| `unit_count` | integer | Number of units in the loaded graph. |
| `running_process_count` | integer | Number of tracked child processes, including service hooks and reload commands. |
| `failed_unit_count` | integer | Number of units in the failed phase. |

## Unit status and property replies

`is-active` returns the phase and a line feed. Its phase is one of `inactive`,
`waiting`, `starting`, `active`, `stopping`, `backoff`, or `failed`; the
internal `cleaning` phase is rendered as `stopping`. It returns code 0 only
for `active`, and code 3 otherwise. `is-failed` returns the same phase line,
with code 0 only for `failed`.

`status` returns a human-readable unit heading, loaded fragment path, active
phase, the plain properties below, and up to eight recent matching service
logs. It returns code 0 for `active` and 3 for any other phase.

`show` returns newline-separated `Key=value` properties. `show-json` returns
one JSON object followed by a line feed, using the same keys. The current
fields are:

| Fields | JSON type | Plain form |
| --- | --- | --- |
| `Id`, `Description`, `LoadState`, `UnitFileState`, `Delegate`, `ActiveState`, `FragmentPath`, `ControlGroup`, `Result`, `Triggers`, `Listen`, `What`, `Where`, `Type`, `PIDFile` | string | `Key=value` |
| `MainPID`, `NRestarts` | integer | Decimal integer; `MainPID` is 0 when no main process is present. |
| `StartupMS`, `ObservedRuntimeUSec`, `CPUUsageUSec`, `MemoryCurrent`, `TasksCurrent`, `NextTriggerMS`, `MountID`, `MappingActive`, `SwapActive`, `TimeoutIdleUSec` | integer or JSON `null` | Decimal integer or `n/a`. |
| `Ready` | boolean | `yes` or `no`. |

Unavailable cgroup counters and unit-kind-specific properties are JSON
`null`. `Processes=` may additionally appear in plain output when a cgroup
process listing is available; it is not part of the JSON object. Consumers
should use keys rather than depend on property ordering.

`is-enabled` returns `enabled\n`, `disabled\n`, or `masked\n`. `cat` returns
the source fragment preceded by a `# <path>` line; native fstab and crypttab
units return their generated representation. `dependencies` returns
depth-first lines for required and wanted units, containing each unit and its
current phase, indented by dependency depth. Its text is capped at 55 KiB and
ends with a listing-limit marker if truncated.

## Unit operations

`start`, `stop`, `restart`, `reload`, `reload-or-restart`, and `isolate` may
keep the connection open until the requested job resolves. The manager
currently gives a pending job up to 905 seconds. A successful completed job
returns code 0 with an empty body; a failed job returns code 1 with a
diagnostic line. The corresponding `*-nowait` commands return after the
manager accepts the operation, with an empty body and code 0; that code does
not promise that the unit later becomes ready.

`reload` applies only to active service units. It runs the configured reload
command when present, otherwise it sends `SIGHUP` to the main process.
`reload-or-restart` reloads an active unit when it has a reload command,
restarts an active unit without one, and starts an inactive unit. `isolate`
requires a target unit and waits for the target isolation job to resolve.

`enable`, `disable`, `mask`, `unmask`, `set-default`, and `reset-failed`
return an empty body on success. `set-default` requires an unmasked target.
`enable` fails for a masked unit. `mask` fails for the manager's current or
configured default target. `isolate` fails when its unit is not a target, is
masked, or another isolation is already in progress.
`daemon-reload` returns an empty body on success and a diagnostic with code 1
if the new configuration cannot be loaded. `daemon-reexec` is system-manager
only; it returns code 1 if the re-execution handoff is refused. `poweroff`,
`reboot`, and `halt` are system-manager-only and return code 0 after the
shutdown action is accepted. `exit` is available only to a user manager.

## Listings, timing, and graph replies

`list` and `list-files` return up to 96 tab-separated rows per request:

```text
UNIT<TAB>PHASE_OR_FILE_STATE<TAB>DESCRIPTION<LF>
```

`list` uses the current phase; `list-files` uses `enabled`, `disabled`, or
`masked`. The request argument is the zero-based graph-unit index. These two
commands do not include a continuation header: advance the index by 96 until
a page has fewer than 96 rows; a cursor beyond the graph returns an empty
body.

`list-sockets` and `list-timers` scan up to 96 graph-unit indexes per page.
The first body line is the next index, or `0` when the page reaches the end.
Following lines are:

```text
UNIT<TAB>PHASE<TAB>TRIGGERED_UNIT<TAB>DETAIL<LF>
```

Only matching socket or timer units produce rows, so a page may contain no
rows while still returning a nonzero continuation index. Socket `DETAIL` is
the listener address (`tcp:`, `udp:`, `unix-stream:`, or `unix-datagram:`).
Timer `DETAIL` is remaining milliseconds or `-` when no deadline is pending.

`times` returns up to 96 graph-unit rows for the requested index. At index
zero it first emits one manager row:

```text
@<TAB>MANAGER_INIT_MS<TAB>TARGET_READY_MS_OR_DASH<TAB>TARGET_UNIT<TAB>MANAGER_PID<LF>
```

Each unit row is:

```text
UNIT<TAB>START_MS_OR_DASH<TAB>READY_MS_OR_DASH<TAB>PHASE<TAB>OBSERVED_RUNTIME_US_OR_DASH<LF>
```

Advance the requested index by 96 to continue. The manager row appears only
on the index-zero request.

`graph` returns the adjacency row at the requested graph-unit index: the
unit name followed by zero or more tab-separated start-order prerequisite
unit names. The compiled edges include dependency and ordering constraints;
they are not limited to hard `Requires=` dependencies. It returns one row
per request and an empty body for an index past the graph.

`boot-samples` requires a completed boot target and available boot-learning
samples. It returns a header followed by rows for units with nonzero sample
durations:

```text
EPOCH<TAB>TARGET<TAB>CPU_COUNT<TAB>JOB_LIMIT<TAB>NEXT_INDEX[<TAB>STORAGE_JOB_LIMIT]<LF>
UNIT<TAB>16_HEX_DIGIT_FINGERPRINT<TAB>DURATION_US<LF>
```

Pages scan 128 graph indexes; use `NEXT_INDEX` as the next request cursor,
with zero meaning the final page. A request before readiness or without
learning data returns code 1. An invalid cursor returns code 2.

## Log replies

`logs`, `logs-json`, `logs-err`, and `logs-err-json` return at most the last
24 matching records from the bounded in-memory log ring. The `err` commands
select only records whose priority is `err`; other commands include all
priorities. Output also stops once the text reaches the manager's 44 KiB
rendering limit. Plain records use:

```text
[MONOTONIC_MS ms] UNIT PRIORITY: MESSAGE<LF>
```

The JSON variants return JSON Lines with these fields and types:

| Field | JSON type | Meaning |
| --- | --- | --- |
| `seq` | integer | Log sequence number. |
| `monotonic_ms` | integer | Monotonic milliseconds since boot. |
| `timestamp_ms` | integer | Wall-clock milliseconds since the Unix epoch. |
| `unit` | string | Unit name. |
| `priority` | string | `info`, `warning`, or `err`. |
| `message` | string | Log message. |

`logs-fetch` and `logs-wait` use an opaque nonzero log epoch and a sequence
number. Their body starts with:

```text
EPOCH<TAB>AVAILABLE_SEQUENCE<TAB>LOST_COUNT<LF>
```

It is followed by zero or more rows:

```text
SEQUENCE<TAB>MONOTONIC_MS<TAB>UNIX_TIMESTAMP_MS<TAB>PRIORITY<TAB>UNIT<TAB>MESSAGE<LF>
```

If the requested epoch differs from the manager's current epoch, sequence
replay starts at zero. `AVAILABLE_SEQUENCE` is the newest sequence held by
the manager. `LOST_COUNT` reports records overwritten from the bounded ring
since the requested position. A response can stop before `AVAILABLE_SEQUENCE`
to fit the packet limit; continue from the last returned sequence. An empty
record section means no records follow the supplied cursor.

`logs-fetch` returns the current batch immediately. `logs-wait` returns a
batch immediately when the cursor is behind; when it equals the current
cursor, the connection remains open until a new log arrives. At most eight
log waiters can be held at once; excess waiters return code 1. A long-poll
client must not apply an ordinary short receive timeout.

## Versioning and compatibility

R1 is the only protocol version accepted by this implementation. Within R1,
the framing, existing command meanings, exit-code meanings, and existing
tabular field order and types, and existing JSON field types and meanings
are stable. JSON clients must ignore unknown object keys so compatible
optional JSON fields can be added. New commands may be added without changing
existing commands. A change to packet framing, existing field types or
meanings, or existing command result semantics requires a new protocol
version; clients must reject a version they do not implement.

For CLI syntax, aliases, and user-facing formatting, see the
[rynctl interface](rynctl.md). The control socket is a local API, not a
systemd D-Bus protocol.
