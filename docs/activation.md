# Timer and path units

A timer or path unit watches for an event and starts a service through the usual dependency scheduler. Activating the watcher leaves its service dormant until the event arrives. Set `Unit=NAME.service` to select the service, or use the matching base name by default. Importing a watcher with an unknown service fails graph validation. The `[Unit]` dependency fields also work for the watcher itself.

```ini
# cleanup.timer
[Timer]
OnActiveSec=5min
OnUnitActiveSec=1h
```

```ini
# reconcile.path
[Path]
PathChanged=/var/lib/example/inbox
Unit=reconcile-worker.service
```

Use `rynctl start`, `stop`, `enable` and `mask` on watcher names with the `.timer` or `.path` suffix. `rynctl list-timers` displays the service and milliseconds until the next expiration. `--json`, `--all` and `--state` also apply to that listing.

## Timers

`OnBootSec=` schedules one expiration relative to the kernel boot for system units and manager startup for user units. Past deadlines are eligible as soon as the timer starts. `OnActiveSec=` schedules one expiration relative to activation of the timer itself. `OnUnitActiveSec=` schedules repeat expirations relative to a successful launch of its service. With no other starting condition, its first expiration follows that same interval after timer activation. Repeat intervals must be at least 25 ms. Durations accept `ms`, `s`, `min`, `h`, and `d` through 365 days.

`OnCalendar=` accepts `minutely`, `hourly`, `daily`, `weekly`, `monthly`, `yearly`, `quarterly`, and `semiannually` aliases, or an explicit UTC schedule. Up to 32 distinct `OnCalendar=` lines form a union; simultaneous matches coalesce into one service activation. An explicit schedule can include weekday names or ranges, `[YEAR-]MONTH-DAY`, and `HOUR[:MINUTE[:SECOND[.FRACTION]]]`; the day field also accepts `last` for the final day of each selected month. Fractional seconds accept one to nine decimal digits and apply to each selected second. Other fields accept `*`, comma lists, inclusive `..` ranges, and `/STEP` increments. For example, `Mon..Fri *-Jan..Mar-1,15 8..18/2:0,30:00.125` selects every other hour from 08:00 through 18:00 at 125 milliseconds after each selected second on listed weekdays and dates. Weekday, date, and time conditions must all match. Time-zone names and locale-dependent schedules are rejected. Weekly means Monday at midnight. Calendar timing and monotonic timing use different Linux clocks and belong in separate timer units. A wall-clock change recalculates the next calendar boundary. Missed occurrences coalesce. Timers do not wake a suspended machine.

Set `Persistent=yes` with `OnCalendar=` to catch up once when one or more calendar occurrences elapsed while the timer manager was stopped. The first activation records a baseline without running the service. Later runs update a private, per-unit timestamp atomically after the trigger is queued. System timestamps live under `/var/lib/rynit/timers`; user timestamps live under `${XDG_STATE_HOME:-$HOME/.local/state}/rynit/timers`. Monotonic timers cannot use `Persistent=yes`.

A running foreground service continues its existing invocation when another event arrives. A completed oneshot can run again. Multiple events received while a oneshot is busy coalesce into at most one follow-up invocation. Stopping a watcher closes its event source. Work already accepted by the job queue can finish.

## Filesystem events

A path unit accepts up to 32 distinct conditions; any matching condition can activate the service, and duplicate conditions are coalesced. Path conditions share one inotify instance per unit and use the same 100 ms event coalescing. Paths must be absolute and normalized, with up to 32 components.

- `PathExists=` fires on initial presence or a transition to a new present file. Watching a symbolic link observes the link itself.
- `PathExistsGlob=` accepts component-wise `*`, `?`, bracket patterns and backslash escapes. It fires when at least one matching path appears, including a match in a newly created matching directory. Hidden names require an explicit leading dot in the pattern. Directory traversal does not follow symbolic links. Expansion is bounded to 256 matching directories, 65,536 scanned entries and 1,024 directory watches per condition; an over-limit pattern fails activation instead of consuming unbounded resources.
- `PathChanged=` detects file creation, removal, replacement, metadata changes and writable closes. A directory watch observes direct entries.
- `PathModified=` has the same presence and replacement behavior as `PathChanged=`, and also reacts to in-place writes before the writable file descriptor closes.
- `DirectoryNotEmpty=` fires for an initially nonempty directory or a transition to nonempty. It observes direct entries.

The watcher follows directory creation and replacement by observing existing ancestors. It opens each ancestor with symlink traversal disabled and binds watches to those directory descriptors. Use `/run` for runtime paths on Artix. Repeated events on the same path coalesce within 100 ms. Overflow triggers a recheck. These policies are designed for observable local filesystems where inotify is available.

Calendar expressions still cannot wake timers from suspend. Last-day monthly recurrence is verified across common and leap years in Artix KVM, together with fractional-second firing and Dinit recovery; see [the r49 report](../benchmarks/results/last-day-calendar-r49/README.md). `PathExistsGlob=` passed parser, manager integration, Artix KVM activation, and Dinit recovery checks; see [the r47 report](../benchmarks/results/path-glob-r47/README.md).
