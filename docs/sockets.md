# Socket activation

A `.socket` unit binds a listener and becomes ready. The first connection or datagram then activates the foreground service. The kernel retains queued traffic during startup. The manager owns the listener until the socket unit stops, and the service handles accept or receive operations on its inherited descriptor. Rynit uses one-shot epoll notifications to suspend activations while a service starts, runs or recovers. [Linux epoll interface](https://man7.org/linux/man-pages/man7/epoll.7.html)

```ini
# example.socket
[Unit]
Description=Example local socket

[Socket]
ListenStream=/run/rynit/sockets/example.sock
SocketMode=0600
```

Define the executable in `example.service`, or set `Service=another.service` in the socket definition. Start `example.socket` for the current boot, or use `rynctl enable --now example.socket` in the system manager. Use `rynctl list-sockets --json` for listeners with their resolved addresses and activating services. For ordinary listener-passing services started directly, at least one associated socket must already be active. For `Accept=yes`, start the socket and let an incoming connection create the service instance. A service can use `Requires=` to bring up its socket during explicit or dependency-based starts.

- `ListenStream=` opens a Unix stream or TCP socket. `ListenDatagram=` opens a Unix datagram or UDP socket. Pass an explicit numeric address and port for TCP or UDP. Use brackets for IPv6. IPv6 listeners are IPv6-only.
- Use `unix:NAME` for a Unix socket under the manager's `sockets/` directory. The system directory is `/run/rynit/sockets/`. The user directory is `$XDG_RUNTIME_DIR/rynit/sockets/`. The parser also accepts `/run/rynit/sockets/NAME` as the system spelling of a socket in the manager's directory.
- Unix sockets default to `SocketMode=0600`. Use octal read and write permissions to grant other clients access. `Backlog=` accepts 1 through 4096 on streams, with a default of 128, subject to the kernel limit. [Linux Unix domain sockets](https://man7.org/linux/man-pages/man7/unix.7.html)
- Each unit defines one listener. A service may receive up to 16 listeners from distinct units. Start all desired listeners before the service. Socket ownership directives and repeated listeners within one unit remain unsupported.
- `Accept=yes` is supported for stream sockets targeting `Type=simple` or `Type=exec` services. Rynit accepts each connection and starts one supervised process instance with the connected stream on stdin and stdout; stderr remains in the service log. Instances run serially per service, with at most 64 accepted connections queued in memory. When full, Rynit pauses listener readiness so the kernel backlog applies backpressure. All socket units for a service must use the same `Accept=` setting. `Console=yes` and `Restart=` policies are rejected for these services. Stopping the socket drains the active instance and discards queued connections. Service templates, per-connection environment variables, and parallel instance execution are not supported.

## Inherited descriptors

The service reads `RYNIT_LISTEN_FDS`, a comma-separated sequence such as `example.socket=8,example-udp.socket=9`. Entries are in unit-name order. The descriptor numbers are process-specific. Services should identify listeners by name, validate their socket types, take ownership of the descriptors, and mark them close-on-exec before spawning unrelated programs. A notification-based service also receives the distinct `RYNIT_NOTIFY_FD` descriptor for readiness.

A service can see the same listening socket across restarts. It should close its own descriptor when finished. An explicit shutdown of the socket from the service would also affect the manager's descriptor.

Stopping or restarting a socket gracefully stops the service that inherited it and waits for its supervised processes to drain. Any other active sockets remain available for future activation. Terminal service failures suspend activation until an administrator resets the failure or starts the service explicitly. Short-lived clean exits are subject to a 250 ms minimum interval between traffic-driven starts for the same service.

## Optional `sd_listen_fds` adapter

Install `rynit-compat` in the Artix guest and use `rynit-sd-listen` in the
socket-activated service's `ExecStart=`. Start the associated `.socket`
units before activating the service.

```ini
[Service]
Type=exec
ExecStart=/usr/lib/rynit/compat/rynit-sd-listen -- /usr/bin/example-daemon --foreground
```

The adapter verifies inherited descriptors, places them in consecutive slots
starting at 3, and directly executes the daemon. It sets `LISTEN_PID`,
`LISTEN_FDS`, and `LISTEN_FDNAMES`. The names are the full Rynit `.socket`
unit names in the same order as in the native manifest. The daemon keeps the
same supervised PID and credentials. The adapter requires an absolute
executable path and applies only to services that opt in. [systemd descriptor handoff](https://www.freedesktop.org/software/systemd/man/latest/sd_listen_fds.html)

Scope is limited to pass-through listening sockets for one foreground
process. A daemon that also uses `Type=notify` can send Rynit's native
readiness packet through `RYNIT_NOTIFY_FD` or use the opt-in `sd_notify`
adapter. `Accept=yes` uses Rynit's native per-connection process path and does
not use the descriptor adapter.
[Combining socket and notification adapters](notification.md)
