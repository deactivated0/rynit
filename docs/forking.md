# Forking services

`Type=forking` runs a self-daemonizing command under the system manager. The launcher writes or refreshes `PIDFile=` and exits successfully when the daemon is ready. Rynit verifies that the identified process is a live child adopted by PID 1 in the service's own cgroup. That handoff releases readiness dependencies. The original launcher counts against `TimeoutStartSec=` until handoff completes. [systemd service startup contract](https://www.freedesktop.org/software/systemd/man/latest/systemd.service.html#Type=) · [Dinit background processes](https://davmac.org/projects/dinit/man-pages-html/dinit-service.5.html)

```ini
[Service]
Type=forking
ExecStart=/usr/local/bin/example-daemon --pid-file /run/example/daemon.pid
PIDFile=/run/example/daemon.pid
Restart=on-failure
TimeoutStartSec=10s
TimeoutStopSec=5s
```

The PID file contains one decimal process ID. A relative filename is resolved under `/run`, and `/var/run/` is normalized to `/run/`. Place the file in a private directory owned by root or the configured service UID. Paths stay within the trusted runtime tmpfs. Rynit rejects symlinks, group-writable or world-writable paths, multiple links to the same file, nonregular files, and unchanged files from a previous start. Create any needed directory as part of packaging or launcher setup.

`rynctl show UNIT` reports the adopted process as `MainPID` along with the normalized `PIDFile`. The supervisor retains the daemon's pidfd for signaling and uses the ordinary child reaper for its exit status. A failed launcher or handoff cleans up the whole service cgroup. This service type requires the system manager, cgroup v2 and `cgroup.kill`. [Linux pidfd semantics](https://man7.org/linux/man-pages/man2/pidfd_open.2.html) · [Linux cgroup v2](https://docs.kernel.org/admin-guide/cgroup-v2.html)

The optional migration package can stage Dinit `bgprocess` and systemd `Type=forking` definitions with a PID file that meets these requirements. Use `--dry-run` to check the input before writing a native definition. Socket activation can also start a forking service when its daemon preserves the inherited listeners through daemonization.
