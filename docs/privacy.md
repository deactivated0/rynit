# Rynit privacy and local data

Rynit runs service management on the machine it boots. The manager and its
bundled tools have no telemetry, analytics, crash uploader, or cloud account
setup. Configuration, management and log access use the local filesystem and
kernel-authenticated Unix sockets. An administrator can configure TCP or UDP
listeners for socket-activated services. Services, third-party commands, and
syslog receivers have their own network and privacy policies.

A current-source host syscall audit rerun on commit `5e387cd` traced the
Rynit user manager and selected bundled helper paths. Across 22 traced
processes it observed no IPv4/IPv6 socket creation or connect calls; loopback
IPv4 and Unix-domain controls checked the tracer. See the [latest runtime
report](../benchmarks/results/privacy-runtime-current-host-34846e1/README.md)
for exact command scope, binary/build context, reproduction steps, and limits.
The [retained trace hash and reproduction](../benchmarks/results/privacy-runtime-current-host-34846e1/README.md)
identify the Games2 artifact used for that run; the report also retains the
original `34846e1` run. The earlier
[current-host report](../benchmarks/results/privacy-runtime-current-host-r1/README.md)
contains its original build hashes. This is scoped runtime evidence, not proof
about PID 1, every manager mode, helper command, service, or third-party
executable.

An earlier Artix QEMU TCG run also exercised persistent logging,
`CaptureOutput=no`, and `rynctl cat --redact` with no network device attached.
That run used source commit `f2a4a6a`; its setup and limits are in the
[historical guest report](../benchmarks/results/privacy-runtime-r4/README.md).

## What the components handle

| Component | Data and destination |
| --- | --- |
| Manager | Reads unit files, the local account database when named credentials are used, service environment files, and Linux process and cgroup information required for supervision. Keeps service state, timings and recent captured output in memory. |
| Boot configuration | Stores the default target, enabled units and masks in local manager state. System settings live in `/var/lib/rynit/boot.conf`. |
| Compiled graph | An optional local cache under `/etc/rynit/` stores parsed definitions and source file metadata. It can include inline environment values from unit definitions. |
| Analyzer | Reads manager timings and local process and kernel counters. Boot learning is optional and keeps workload fingerprints and timing samples in local state. |
| Logging | The manager keeps at most 96 recent records with the unit name, timestamps, severity and captured text. `rynlogd`, when started, writes the local archive and can send records to a configured local Unix syslog socket. |
| Gaming helper | Stores the selected settings and per-game profiles locally. It reads kernel CPU and cgroup data as needed to apply explicitly requested limits. |
| Compatibility and migration tools | Translate invocations to local operations or read existing unit definitions and stage converted files locally. |

The logger and reader use the kernel boot UUID to group local history.
The log epoch identifies a manager's in-memory stream across successive
requests. Rynit does not generate a machine or user tracking identifier.
See the [logging format and retention controls](logging.md).

## Handling credentials

Authorized callers can read the unit text with `rynctl cat`, so keep
credentials out of inline `Environment=` values and command arguments.
`rynctl cat --redact` replaces values from inline `Environment=` assignments
before displaying the unit; it does not redact secrets embedded in command
arguments or other directives. Review output before sharing it. Use protected
`EnvironmentFile=` inputs or the service's own credential mechanism. Ordinary
status and properties do not enumerate a service's environment variables.
Service output can include any text the service
writes, including secrets. Service messages are stored as emitted apart
from bounded length and character handling. Configure applications to
avoid writing credentials or tokens. `CaptureOutput=no` discards a service's
output before it reaches the manager's ring. This also excludes that output
from the optional archive and syslog forwarding. See the
[service output rules](units.md#service-output).

Persistent history is enabled only by starting `rynlogd`. The shipped
`default.target` does not start it: a manager integration test loads both
shipped unit files, verifies that the daemon remains inactive after the
default target reaches readiness, and confirms that no archive directory was
created. The writer creates archive directories with mode `0700` and lock and
segment files with mode `0600`. Readers and writers reject pre-existing archive
directories with any group or other permission bits set. The archive parent
must be owned by the logger user and not writable by group or other users; its
read and search bits do not expose protected archive contents. Omit its
syslog option to retain records locally. The archive has configurable size
and age limits (`--max-size` and `--max-age`) and supports immediate deletion
with `rynlog --vacuum-size` or `rynlog --vacuum-time`. Age expiration removes
sealed segments; the active segment remains available to the writer. A
service configured with `Console=yes` writes directly to the console, which a
VM monitor or administrator-configured console recorder may capture.

See the [threat model](security.md) for file and peer authentication and the
[unit reference](units.md) for the configuration and environment rules.
