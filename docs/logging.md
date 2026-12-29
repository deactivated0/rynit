# Logs and persistent history

`rynlog` reads the supervisor's bounded memory ring. It can follow service output over an event-driven control connection with `-f`. Filtering runs in the reader and uses unit names, wall time and `-p err`. Human-readable times are milliseconds since that launch of the manager. JSON also carries the kernel boot ID and Unix time in milliseconds.

```sh
rynlog -u dbus.service -f
rynlog -b -1 -p err --json
rynlog --since today
rynlog --since "1 hour ago"
rynlog --disk-usage
rynlog --vacuum-size=32M
rynlog --vacuum-time=30d
```

`--since today` starts at local midnight. Relative filters accept an integer followed by seconds, minutes, hours, or days and `ago`, for example `--since "1 hour ago"`.

Install `rynit-tools` and enable `rynlogd.service` in the system manager to retain history. The user manager can run `rynlogd --user` within its session. Neither logger runs unless started. A service that must shut down before the logger can declare `After=rynlogd.service`. The normal system archive is `/var/lib/rynit/log`. User archives use `$XDG_STATE_HOME/rynit/log`, or `$HOME/.local/state/rynit/log`. When absent, the writer creates the state and archive directories with owner-only mode `0700`, and lock and segment files with mode `0600`. The archive directory must remain owner-only. Its parent must be owned by the logger user and cannot be writable by group or other users; read and search permission on that parent are allowed because archive contents remain inaccessible. Readers and writers reject archive directories with group or other permission bits set and reject unsafe parents.

To also forward live records to a local syslog daemon, add `--syslog-socket=/run/syslog/rynit.sock` to the log worker's `ExecStart=` and configure the daemon to receive Unix datagrams there. Use a socket in a directory controlled by the trusted receiver. Each datagram carries an RFC 5424 message with the user facility, the matching severity and a unit name before the text. The receiver can supply the receive time. The archive retains the original timestamps.

Forwarding starts after the worker has caught up with the archive. It sends from the log worker after local append and skips the remainder of a batch if the socket is missing, replaced or full. The next batch tries the configured path again. There is no retry queue, so the local archive is the place to look for records missed by the receiver. Keep the syslog receiver's output out of the Rynit service log stream if it reprints forwarded messages. [RFC 5424](https://www.rfc-editor.org/rfc/rfc5424)

For syslog-ng, define a dedicated source and reference it from a log path that writes to your chosen destination. The matching `rynlogd` argument for this source is `--syslog-socket=/run/rynit-syslog.sock`. [syslog-ng source options](https://syslog-ng.github.io/admin-guide/060_Sources/220_unix-stream_unix-dgram/001_unixstream_source_options.html)

```text
source s_rynit {
    unix-dgram("/run/rynit-syslog.sock" flags(syslog-protocol) perm(0600));
};
```

The writer uses the same authenticated IPC as `rynlog`. At most eight subscribers can wait for new records. The manager does no persistent log filesystem I/O. Under output pressure it keeps at most 96 captured lines, caps each input line at 768 bytes, limits per-stream messages, and reports sequence gaps to the writer and live viewers. An overlong line is discarded as a whole with a bounded warning; Rynit never stores its truncated prefix as a complete record. A subscriber that falls behind may therefore lose records. Service output connected directly to the console stays on the console.

Set `CaptureOutput=no` in a unit's `[Service]` section to disable capture
for the service and its lifecycle hooks. Rynit directs those output streams
to `/dev/null` and skips the corresponding pipes and event registrations.
An `Accept=yes` socket service keeps its existing connection on standard
input and output. The setting applies to future launches. Earlier records
remain subject to normal retention, and manager diagnostics remain available.
For direct console output, leave capture at its default and set `Console=yes`.

The archive rotates at 2 MiB per segment by default and limits retained segments to 64 MiB or 128 files. `rynlogd --segment-size=SIZE --max-size=SIZE` configures those limits. A segment size must be 4 KiB to 16 MiB, and the archive size must be at least one segment; size suffixes are `K`, `M`, or `G` and use powers of 1024. Add `rynlogd --max-age=30d` to expire sealed segments 30 days after their last write; the logger schedules the next cleanup for the oldest segment's expiry and adds no retention timer when `--max-age` is unset. Active segments are never removed. `rynlog --disk-usage` reports logical segment bytes, excluding lock files. `rynlog --vacuum-size=32M` removes oldest sealed segments until the size limit is met or only active segments remain; its reported usage can stay above the requested limit while an active segment remains. `rynlog --vacuum-time=30d` immediately removes sealed segments at least 30 days old. Both forms preserve active segments. Boot offsets are relative to the current kernel boot. `rynlog -b -1` selects the newest earlier boot with retained records. Age values are positive integers with an `s`, `m`, `h`, `d`, or `w` suffix.

Service output is decoded lossily as UTF-8, then bounded to 768 bytes at a character boundary before entering the ring. This keeps malformed byte streams from expanding into records that fail the stricter re-execution snapshot validator. If the 64-bit sequence counter is exhausted, the ring starts a fresh epoch at sequence 1 instead of wrapping and duplicating cursor values.

The writer seals output on normal stop. It locks the archive against another writer, recovers the last valid line of an interrupted segment, and resumes after the last archived sequence. Sealed segments are synchronized. Open segments flush to the kernel between batches. Use `--sync` to synchronize each batch when recent records need stronger power-loss durability. With default asynchronous writes, a sudden power loss can discard the uncommitted tail. Readers validate records and bound reads before formatting them for the terminal.

The archive and logger use Rynit's log format. Artix KVM verifies live syslog-ng forwarding, writer crash recovery, a deliberately torn active-segment tail, read-only archive failure and recovery, rotation, vacuum and previous-boot reads. The logger tests also fill an isolated 4 MiB tmpfs mounted at the archive path, verify the writer reaches a failed state while management stays responsive, then restore storage and confirm persistent logging resumes. This does not fill the system root filesystem and does not cover storage endurance or physical power-loss durability. [ENOSPC recovery results](../benchmarks/results/log-enospc-r103/README.md) · [Read-only archive recovery results](../benchmarks/results/log-readonly-recovery-r81/README.md)

The current-source Artix package was also exercised across two QEMU boots: it recovered from read-only archive storage and logger ENOSPC, logged after exhausting the disposable guest root filesystem, retained previous-boot records, vacuumed old segments, and recovered after a writer crash. Both test boots shut down cleanly. This validates guest fault-injection paths, not physical power-loss durability or drive endurance. [Current-source logging traces](../benchmarks/results/artix-desktop-current-source-r1/README.md#persistent-logging)

Recovery trims a malformed active tail to the valid prefix. A storage read error or premature EOF relative to the recorded file size stops recovery before trimming the affected file. The archive rejects multiply linked files. With `--sync`, creating a segment also synchronizes its directory entry. [Regression tests and Artix traces](../benchmarks/results/log-recovery-r1/README.md)

## Version 1 formats

The [R1 control protocol](ipc.md) carries the live stream. Start with
`logs-fetch` and argument `0 0`. The reply body begins with three
tab-separated decimal fields and a newline: epoch, latest available sequence
and number of lost records. Each subsequent newline-terminated record
contains six fields, split at the first five tabs:

```text
sequence<TAB>monotonic_ms<TAB>timestamp_ms<TAB>priority<TAB>unit<TAB>message<LF>
```

A complete encoded record is at most 2,560 bytes including its final LF, so
the bytes before the LF are limited to 2,559. Readers must reject longer
records. This limit applies to the full encoded record, including numeric
fields, separators, unit name, and message; it is separate from the 768-byte
limit on each captured service-output line.

The priority is `info`, `warning`, or `err`. Messages may contain tabs.
Sequence numbers start at 1 and are contiguous within each live batch.
When the epoch changes, count from sequence zero before applying the gap.
For the next request, pass the returned epoch and the last **consumed**
sequence. A single reply can be smaller than the available range. Switch to
`logs-wait` after reaching the latest sequence to wait for a change.

Archive segments use filenames with a 20-digit decimal segment number and
suffix `.rlog` for sealed segments or `.open` for an active segment.
The first line is `RYNIT-LOG-1<TAB>boot_id<TAB>epoch<LF>`. The boot ID is
the kernel's UUID for the current boot. The remaining lines use the live
record format and must have strictly increasing sequence numbers. Readers
must allow gaps when the writer missed records. The active file can end in
an incomplete record after interruption. Archive tooling treats that tail
as a recovery case.

`rynlog --json` emits one JSON object per line with numeric `seq`,
`monotonic_ms` and `timestamp_ms` fields and string `boot_id`, `unit`,
`priority` and `message` fields. `monotonic_ms` is relative to the manager
launch. `timestamp_ms` is Unix wall time in milliseconds. Local syslog
forwarding is configured separately as described above.

## Format versioning and compatibility

The `RYNIT-LOG-1` archive header is the format version selector. A version 1
segment header has exactly three tab-separated values: the marker, the
36-character kernel boot UUID, and a positive decimal manager log epoch.
Each record is one newline-terminated UTF-8 line with the six fields shown
above. Message text can contain tabs but not line breaks. Record sequence
numbers increase within a segment; gaps are valid when records were dropped
before archival. A reader must not interpret an unknown archive marker as
version 1.

The reader accepts segments up to 16 MiB and rejects malformed headers,
invalid records, and non-increasing sequence numbers. The active `.open`
segment may have an incomplete tail after interruption; recovery preserves
its valid prefix and seals it. A storage read error is not treated as a torn
tail. Archive writers must keep the version 1 header and record field order,
types, and meanings stable. Any incompatible archive layout needs a new
header version. JSON Lines consumers should ignore unknown object keys; the
existing keys and types must keep their meanings.

`rynlog --json` uses this object schema for both archived and live records:

| Field | JSON type | Meaning |
| --- | --- | --- |
| `seq` | integer | Sequence within the manager log epoch. |
| `monotonic_ms` | integer | Milliseconds since that manager started. |
| `timestamp_ms` | integer | Wall-clock milliseconds since the Unix epoch. |
| `boot_id` | string | Kernel boot UUID. |
| `unit` | string | Unit name. |
| `priority` | string | `info`, `warning`, or `err`. |
| `message` | string | UTF-8 log message; captured output is bounded before storage. |
