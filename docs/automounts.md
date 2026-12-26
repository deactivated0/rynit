# Automount units

A system `.automount` unit arms a direct Linux autofs trigger. When a process opens the path, the kernel waits while Rynit starts the corresponding `.mount` unit. Rynit acknowledges the access once the backing mount becomes ready. Enable the automount unit to defer the backing mount until first access. [Linux autofs protocol](https://docs.kernel.org/filesystems/autofs.html)

```ini
# srv-cache.automount
[Unit]
Description=Open the cache filesystem on demand

[Automount]
Where=/srv/cache
TimeoutIdleSec=120s
```

Define the backing filesystem in `srv-cache.mount` with the same `Where=` value. The graph rejects missing or mismatched pairs. Automount units inherit the closest configured parent mount dependency. The paired mount is ordered after the trigger whenever both are in the activation transaction. It can also be started explicitly. Use `rynctl list-units --type=automount` or `rynctl show srv-cache.automount` to inspect the trigger.

`TimeoutIdleSec=` accepts whole seconds, up to 365 days. The default and explicit value `0` keep the backing filesystem mounted until it is stopped or the system shuts down. With an idle timeout configured, a short worker asks the kernel whether the mount can expire. The manager also checks for active units with hard dependencies on the backing filesystem. A completed expiry rearms the trigger for the next access. Idle checks run only while a backing filesystem is mounted.

When the backing filesystem fails to start, the requester receives a filesystem error. Later accesses can retry, with a one-second interval between attempts. A normal stop drains the backing mount and then removes the trigger. If the backing filesystem is busy, the stop fails and keeps the trigger and backing mount in place for a retry. Recovery after an external unmount checks the original kernel mount ID before starting the backing filesystem again. [Mount units](mounts.md) · [Linux mount identity lookup](https://man7.org/linux/man-pages/man2/listmount.2.html)

The kernel must supply autofs protocol v5 and unique mount IDs, available on Linux 6.8 and later. Rynit supports direct triggers and optional idle expiry. Multi-key autofs maps and reconnecting to an autofs mount after PID 1 re-execution remain separate work.
