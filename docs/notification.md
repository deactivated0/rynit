# Optional systemd service notifications

Install `rynit-compat` 0.1.0-3 or newer and opt in per foreground service.
The adapter maintains the daemon's original supervised PID and credentials.
It supplies a dedicated per-launch `NOTIFY_SOCKET` address and relays authenticated
`READY=1` and `WATCHDOG=1` datagrams into Rynit's native notification socket.
The optional watchdog interval comes from the same `WatchdogSec=` setting
as the manager's deadline. [Notification ABI](https://www.freedesktop.org/software/systemd/man/latest/sd_notify.html) · [Watchdog environment](https://www.freedesktop.org/software/systemd/man/latest/sd_watchdog_enabled.html)

```ini
[Service]
Type=notify
TimeoutStartSec=5s
WatchdogSec=30s
ExecStart=/usr/lib/rynit/compat/rynit-sd-notify -- /usr/bin/example-daemon --foreground
```

Use `WatchdogSec=` only when the daemon sends heartbeats. Without a watchdog,
the relay exits after forwarding readiness. A watchdog service uses one
event-driven relay while the daemon is alive. The relay needs Linux pidfd
support and one additional service task slot while active. The launcher
requires access to `/proc/self/exe` and `/dev/urandom` inside the service's
configured environment.

The notification sender must be the foreground process running with the
launcher's UID. A service that uses a separate process for readiness,
switches UID before notifying, or changes its main PID requires a native
readiness implementation or a service-specific adapter. The compatibility
relay accepts no file descriptors. It forwards readiness and watchdog
keep-alives only. Status text, reload acknowledgments, barriers, deadline
extension and watchdog-trigger requests require separate support.

For a daemon that also uses `sd_listen_fds`, run the notification adapter
first. Both adapters end by directly executing the next program in the same
supervised process.

```ini
ExecStart=/usr/lib/rynit/compat/rynit-sd-notify -- /usr/lib/rynit/compat/rynit-sd-listen -- /usr/bin/example-daemon --foreground
```
