# Unit definitions

## Text format version 1

Version 1 is the version of this documented syntax and behavior; unit files
do not carry a version header. `Version=1` is not a valid directive. Existing
valid version 1 files must keep their meaning across compatible Rynit
releases. New directives may be added, but older parsers reject unknown
directives rather than silently ignoring them. Existing directive names and
meanings are not redefined within version 1. Any future incompatible format
will need an explicit version-selection mechanism before it is accepted.

Rynit reads a UTF-8 text file per unit, up to 16 KiB and without NUL
characters. The filename starts with an ASCII letter or digit, is at most
96 bytes, and uses ASCII letters, digits, underscores, hyphens, periods,
and `@`. Consecutive periods are disallowed. The filename extension selects
the unit type. The supported extensions are `.service`, `.target`,
`.timer`, `.path`, `.socket`, `.mount`, `.automount`, `.swap`, and
`.crypt`. The `@` character is part of the literal unit name.

Each line is trimmed. Empty lines and lines whose first non-whitespace
character is `#` or `;` are ignored. Inline comments are not recognized.
Every assignment must follow a section header. An assignment has the form
`Key=Value`, with whitespace trimmed around both parts; the first equals sign
separates the key and value. Sections are `[Unit]` or the unit type's exact
case-sensitive section (`[Service]`, `[Socket]`, and so on).
`[Install]` is not supported. Unknown section/directive combinations are
errors. A scalar directive can appear once for its section and key, even if
the section is repeated. Repeatable directives, including dependency lists,
environment entries, ordered hooks, timer schedules, and path triggers, use
the directive-specific merge and clear behavior documented below and in the
linked references. Boolean values are `yes` or `true` and `no` or `false`.

In command arguments, unquoted spaces and tabs separate words. Single and
double quotes preserve spaces. A backslash outside single quotes escapes
the next character. Unclosed quotes and a trailing escape are errors.
Shell operators, expansions and substitutions require an explicit shell
invocation. Dependencies name complete units, including the extension.

Files are the source of truth even when the optional
[compiled graph](compiled-graph.md) is enabled. The compiled cache has its
own version and can be discarded and rebuilt without changing unit-file
version 1.

One manager graph accepts at most 4,096 unit definitions. Each `Requires=`,
`Wants=`, `After=`, and `Before=` list accepts at most 128 whitespace-separated
unit-name entries across all assignments to that key; repeated names count
against the limit. Repeated assignments append entries. An empty assignment
adds no entries and does not clear earlier values. `Requires=` and `Wants=`
activate named units; `Requires=` also waits for dependency readiness and
propagates a later dependency loss, while a failed `Wants=` dependency does
not block the dependent. `After=` and `Before=` only order units that are
already part of the activation graph and do not activate them.

## Loading and service semantics

System units load from `/usr/lib/rynit/system/`, `/etc/rynit/migrated/`,
then `/etc/rynit/system/`. Each later definition replaces the entire
earlier unit of the same name. Use `rynctl cat NAME` to see the selected
definition. `rynctl edit NAME` seeds a local copy when needed, opens it
with `VISUAL` or `EDITOR` without evaluating it through a shell, and reloads
the graph after a successful editor exit. Transactional reload refuses
definition and dependency-edge changes for active or transitional units.
Stop the affected unit, reload, then start it again. The active graph
stays intact if reload rejects the edited configuration. Per-user defaults
live under `$XDG_CONFIG_HOME/rynit/user/` or `$HOME/.config/rynit/user/`.

```ini
[Unit]
Description=An example worker
Requires=local-fs.service

[Service]
Type=exec
ExecStart=/usr/local/bin/example-worker --foreground
Environment="MESSAGE=example worker"
WorkingDirectory=/var/lib/example-worker
User=1001
Group=1001
Restart=on-failure
TimeoutStartSec=10s
TimeoutStopSec=5s
TasksMax=64
```

`Requires` activates dependencies and waits for readiness. Permanently losing a required unit stops live hard dependents. `Wants` also activates dependencies but lets the dependent proceed after a soft dependency fails. `After` orders units already included in an activation. Graph cycles and absent hard dependencies are rejected. A `StartupEstimate=25ms` sets the static scheduling cost. Duration suffixes are `ms` and `s`, with seconds assumed for a bare number.

Use `[Unit] ConditionPathExists=/absolute/path` to start a service only when the path exists; prefix it with `!` to require that the path be absent. Up to 32 conditions are allowed per unit. Multiple conditions use AND semantics, and an empty assignment clears earlier conditions. Conditions are checked when the unit is ready to start, after its ordering dependencies. An unmet condition leaves the unit inactive and succeeds as a skipped start; a hard dependent can continue as though the conditional unit completed without starting. This directive currently applies to service units, follows symlinks for existence checks, and does not support systemd's triggering-condition `|` form.

`Restart=` supports `no`, `on-failure`, `always`, `on-success`, `on-abnormal`, `on-abort`, and `on-watchdog`. Success means exit status zero; abnormal covers signals and startup or watchdog timeouts; abort covers signal termination; watchdog restarts only after `WatchdogSec=` expires. Explicit stops and system shutdown suppress restart. Restart attempts remain bounded by the manager's restart-storm budget. `always` and `on-success` are invalid for oneshot services.

`RestartSec=` sets the base delay before the first automatic restart (1 ms to 900 s; default 100 ms). Later retries double that delay and cap it at `RestartMaxDelaySec=` (1 ms to 900 s; default 900 s). `RestartLimitBurst=` sets the number of consecutive retries allowed before the unit enters failed state (0 to 64; default 6). `RestartResetSec=` resets that count after a stable run (1 ms to 900 s; default 60 s). A burst of zero disables automatic retries while preserving the selected `Restart=` policy's failure reporting.

`rynctl reset-failed` clears every failed unit. `rynctl reset-failed UNIT` clears one unit. Both forms clear the failure state and retry/restart counters; running units are left alone.

`simple` becomes active as soon as its process is forked; an exec failure is reported when that child exits. `exec` waits for the child to complete setup and successfully call `execve` before becoming active. A successful `oneshot` reports its start job complete and becomes inactive by default; set `RemainAfterExit=yes` to keep it active until stopped. `ExecStop` hooks run in order before the main process receives its stop signal, with a bounded timeout and `$MAINPID` expansion. A `.target` file contains a `[Unit]` section with activation and ordering relationships. Environment and argument quoting support single and double quotes. Executables use absolute paths and pass arguments directly to the process. Shell expansions are unavailable unless the definition explicitly invokes a shell.

Repeat `EnvironmentFile=/absolute/path` to load line-based `KEY=value` assignments when the service or hook starts. Prefix the path with `-` to ignore a missing file. Files are limited to 64 KiB each and must be regular files owned by the manager's UID with no group or other write permission; symlinks are rejected. Blank lines and full-line `#` comments are ignored. A quoted value must be wrapped entirely in single or double quotes; backslash escapes the following character outside single quotes. Shell execution and variable expansion are not performed. Later files override earlier files, and `Environment=` values override file values. Up to 16 files and 512 distinct variables are accepted. Changes take effect on the next service start without requiring graph recompilation.

`rynctl isolate TARGET.target` stops active units outside the target's `Requires=` and `Wants=` closure in reverse dependency order, waits for those stops to finish, and then starts the target. `rynctl rescue` and `rynctl emergency` select the packaged `rescue.target` and `emergency.target`. Both targets retain local filesystem access and start an authenticated `agetty` on `/dev/console`; rescue also brings up hostname and loopback services.

Repeat `ExecStartPre=/absolute/path COMMAND-ARG...` up to 16 times to run ordered setup commands before `ExecStart=`. These direct commands inherit the unit's execution policy and join its service cgroup when system cgroup v2 is available; otherwise they use the service's isolated process group. The whole pre-start sequence shares `TimeoutStartSec=` with the main command. A nonzero exit, spawn error, or timeout fails startup and prevents `ExecStart=`; stopping the unit cancels the current hook. Main readiness is reported only after the main command reaches its configured readiness condition.

Repeat `ExecStartPost=/absolute/path COMMAND-ARG...` up to 16 times for ordered post-launch work. Hooks run after the main command starts and before the unit becomes ready, and share its `TimeoutStartSec=` deadline. With a live main process and cgroup v2, hooks join its service cgroup; otherwise they run in isolated process groups. A nonzero exit, spawn error, or timeout fails startup and terminates the main process. Stopping or shutting down while a hook runs cancels it before completing the stop.

A `notify` service receives an inherited datagram fd in `RYNIT_NOTIFY_FD`. It sends one packet with `READY=1` after it can serve requests. With `WatchdogSec=` set, `RYNIT_WATCHDOG_USEC` gives the interval in microseconds. Send `WATCHDOG=1` before that deadline elapses. Hold the fd in the service and close it when spawning unrelated children. Use `Type=exec` for programs whose availability can be defined at exec time.

A `forking` service becomes ready when the launcher succeeds and Rynit verifies the adopted daemon named by `PIDFile=`. [Forking service reference](forking.md)

`Console=yes` directs stdio to the real console in system mode. `NoNewPrivileges=no` is needed for the lab getty, which hands off to the login stack. A system service can set `User=` and `Group=` to numeric IDs or local account names. If `Group=` is omitted for a user found in `/etc/passwd`, Rynit uses that user's primary group. Names resolve from bounded, root-owned, non-writable `/etc/passwd` and `/etc/group` records while loading the unit graph; Rynit does not invoke NSS or perform name lookups when launching a service. Name changes take effect after the next successful graph reload. A user's local `/etc/group` memberships and primary GID initialize the supplementary group list; `SupplementaryGroups=` adds numeric IDs or local group names, accepts up to 32 explicit groups, and an empty assignment clears earlier explicit additions while retaining the database defaults. Rynit rejects root groups for non-root users and fails startup if credential changes fail. User managers cannot change service credentials. The default `TasksMax` is 256 where the cgroup controller is available.

`LimitNOFILE`, `LimitCORE`, `LimitAS`, and `LimitNPROC` set Linux per-process resource limits before the service drops privileges. Values accept a single number or `soft:hard`, `infinity`, and binary `K`, `M`, `G`, or `T` suffixes. An unset limit is inherited. The kernel enforces `LimitNPROC` per real user, with exemptions for privileged processes; use `TasksMax` for cgroup-wide containment. A service fails to start if its requested limit cannot be applied.

`CPUAffinity=0,2-4` restricts the service process and its inherited child affinity to the specified numeric CPUs, with indices from 0 through 1023. Rynit verifies the effective mask during launch and fails the service if the kernel narrows it because CPUs are offline or unavailable through a cpuset. Later CPU hotplug or service changes can alter the effective mask; this setting does not create a persistent cpuset constraint.

## Service output

Set `CaptureOutput=no` in `[Service]` to discard the service's standard
output and standard error, including output from its lifecycle hooks.
Rynit opens no capture pipes for these streams. For `Accept=yes` services,
the accepted connection remains connected to standard input and output.
This setting defaults to `yes`. It conflicts with `Console=yes`.
See the [logging guide](logging.md).

## Resource controls and delegation

System services can set cgroup v2 `CPUWeight` and `IOWeight` from 1 through 10000, and `MemoryMax`, `MemoryHigh`, `MemoryLow`, and `MemorySwapMax` in bytes or with binary `K`, `M`, `G`, or `T` suffixes; `infinity` requests the kernel's `max`. Rynit enables the necessary controllers when a service requests them. A service fails to start if its requested controller or setting is unavailable. Weights distribute resources relative to sibling cgroups; I/O weight effectiveness also depends on the kernel and storage scheduler. Settings apply to the service cgroup and its descendants, and are not live-updated on configuration reload; restart the service to apply new settings.

`Delegate=yes` gives a system service a private cgroup v2 subtree for organizing its own child workloads. Rynit continues enforcing `TasksMax` and any configured resource limits on the service's parent cgroup. The delegated subtree exposes the available `cpu`, `io`, `memory`, and `pids` controllers, sets a maximum depth of four and sixteen descendants, and gives the service ownership of only the directory and cgroup management files needed to create and move child groups. The service starts in the `init` leaf and receives the delegated root in `RYNIT_CGROUP`; it can create a sibling workload cgroup and apply controller settings there. Rynit tracks processes throughout the subtree, stops all descendants with the parent cgroup, and removes an empty delegated tree during service cleanup. `Delegate` is opt-in, system-service only, and requires cgroup v2 with `cgroup.max.depth` and `cgroup.max.descendants`; startup fails with a diagnostic if these controls are unavailable.

System `enable` adds a soft dependency to the configured target on the next normal boot. User `enable` stores the unit in per-user state and adds it to the target selected for each user-manager session, including a target passed explicitly by a session launcher. Use `enable --now` to start it in the current session as well. `mask` prevents future activation, including dependency activation. Stop an already-running instance separately. `get-default` and `set-default` refer to the configured next normal boot or user session. A guest kernel override such as `rynit.target=smoke.target` selects the specified system target for that boot.

`ExecReload=/absolute/path COMMAND-ARG...` runs a direct command while the service remains active. The hook receives `MAINPID` and `RYNIT_MAINPID`; exact `$MAINPID` and `${MAINPID}` argument references are expanded without invoking a shell. `TimeoutStartSec=` bounds the hook, and `rynctl reload UNIT` waits for its exit unless `--no-block` is used. A failed or timed-out hook returns an error and leaves the main service running. A second reload is rejected while a hook is active; stopping the service cancels the hook. Without `ExecReload=`, reload retains the SIGHUP behavior for compatibility. `reload-or-restart` uses the hook when present, restarts an active service otherwise, and starts an inactive service. Manager and Artix tests cover success, no-block, overlap rejection, cancellation, failure, deadline enforcement, PID preservation and the fallback behavior. [Artix reload lifecycle results](../benchmarks/results/exec-reload-lifecycle-r80/README.md) · [Earlier reload CLI results](../benchmarks/results/reload-cli-r74/README.md)

Repeat `ExecStopPost=/absolute/path COMMAND-ARG...` up to 16 times. Hooks run in order after the service process and its cgroup have exited, including when a service fails or is explicitly stopped. They are tracked children with a distinct cgroup per hook where available, and the whole stop-hook sequence shares `TimeoutStopSec=`. A nonzero exit, spawn error, or timeout is reported as a stop failure. The compiled graph cache includes these commands and rejects older cache formats. Rust manager tests cover ordering, failure and timeout; the Artix smoke test additionally checks cgroup placement.

## Event-driven activation

A `.timer` or `.path` unit can activate a service when its deadline or filesystem condition is reached. [Timer and path reference](activation.md)

A `.socket` unit activates its service on incoming connections or datagrams and passes through its listeners. [Socket activation reference](sockets.md)

A `.mount` unit makes a filesystem available as a readiness dependency. [Native mount unit reference](mounts.md)

An `.automount` unit defers its paired filesystem until access and can expire it when idle. [Automount unit reference](automounts.md)

## Migration and compatibility

The optional migration package supports selected flat source directories of explicit Dinit process, scripted and bgprocess units, and systemd simple, exec, forking, main-process notify, oneshot with optional `RemainAfterExit`, `ExecStop`, target, socket, timer and path units. Without `--source`, Dinit and systemd migration read `/etc/dinit.d` and `/etc/systemd/system`. A non-dry-run command without `--output` atomically stages the converted definitions in `/etc/rynit/migrated`; that directory is loaded by the system manager below native `/etc/rynit/system` overrides and above package units. Migration does not change the active init or enable units. Review the generated files, then enable the desired units explicitly. The default destination must not already exist; use `--output` to choose another new directory.

Timer migration accepts OnBootSec, OnActiveSec, OnUnitActiveSec, explicitly UTC OnCalendar rules, Persistent and Unit within [native activation limits](activation.md). Convert local schedules manually, accounting for daylight saving changes. Path migration accepts PathExists, PathExistsGlob, PathChanged, PathModified, DirectoryNotEmpty and Unit. Unsupported options such as RandomizedDelaySec fail conversion. Review repeat behavior, missed runs and event coalescing before enabling watchers. [Artix migration evidence](../benchmarks/results/migrate-watchers-r1/README.md)

The importer supports socket migration. It preserves stream or datagram listener addresses, `Accept=`, socket mode, backlog, and explicit service targets when Rynit supports the combination. Rynit currently accepts `Accept=yes` only for stream sockets targeting simple or exec services; datagram service-per-connection, `Restart=`, service templates, multiple listeners in one unit, and unsupported socket directives are rejected during migration validation. It carries Dinit's automatic-restart default and its restart delay for process and bgprocess units. Restart storm controls use Rynit's defaults of six retries, a stable 60-second reset interval, and exponential delay capped at 900 seconds; native Rynit units can override these with `RestartLimitBurst=`, `RestartResetSec=`, and `RestartMaxDelaySec=` after migration. Named Dinit `run-as=` values map to Rynit `User=` with account-derived primary and supplementary groups. Numeric `run-as=` is rejected because Dinit preserves the manager group and drops supplementary groups, which Rynit cannot represent exactly. Dinit `env-file=` and relative `working-dir=` paths are resolved against the source unit; environment files must be manager-owned, bounded, non-writable assignment files. Dinit `!clear`, `!unset`, and `!import` environment commands, quoting or escaping semantics that Rynit cannot preserve, and missing paths are rejected for manual migration. Repeated systemd `ExecStartPre=`, `ExecStartPost=` and `ExecStopPost=` commands, ordered `EnvironmentFile=` entries (including the optional `-` prefix), `ConditionPathExists=` checks, and named or numeric `User=`, `Group=`, and `SupplementaryGroups=` values are preserved when their values fit Rynit's supported syntax; command prefixes and substitutions that alter systemd execution semantics are rejected for review. Forking conversions require explicit PID files. Notify conversions require `rynit-compat` and a plain absolute executable path. The migrator reports unsupported directives, nested configuration, aliases, unknown dependencies and conversions that would change mandatory service start ordering. Privilege settings warrant review. The output directory must be new: the migrator writes and synchronizes every unit in a private sibling directory, then publishes the completed set with a no-replace atomic rename. Verify the generated definitions before installing them in the guest.

```sh
rynctl migrate dinit --dry-run
rynctl migrate dinit
rynctl migrate systemd --dry-run
rynctl migrate systemd

rynctl migrate dinit --source ./dinit-units --dry-run
rynctl migrate dinit --source ./dinit-units --output ./native-units
rynctl migrate systemd --source ./systemd-units --dry-run
```

The compatibility package installs `/usr/lib/rynit/compat/systemctl`. Invoke that path explicitly or put its directory first on the `PATH` for a specific tested script. It forwards the native `rynctl` commands, including `daemon-reexec`, `list-sockets`, `list-timers`, `isolate`, `rescue`, and `emergency`. It accepts `--output=json`, `--output json`, `-ojson`, and `-o json`; unsupported output formats, options, and commands return an error. The package also provides opt-in `sd_listen_fds` and `sd_notify` adapters. D-Bus compatibility remains outside the package's current scope. [Socket adapter configuration](sockets.md#optional-sd_listen_fds-adapter) · [Notification adapter configuration](notification.md)
