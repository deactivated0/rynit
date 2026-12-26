# Native mount units

Use a `.mount` unit to start a filesystem with the service graph. Services use `Requires=` to wait for the mount before launching. Mount units automatically require the nearest configured ancestor of their target and of any absolute source, including a bind source. The manager reverses that order during shutdown.

```ini
# srv-cache.mount
[Unit]
Description=Volatile cache filesystem

[Mount]
What=tmpfs
Where=/srv/cache
Type=tmpfs
Options=size=64m,mode=0750,nosuid,nodev,noexec
TimeoutSec=10s
```

Run `rynctl start srv-cache.mount`, `rynctl show srv-cache.mount`, or `rynctl list-units --type=mount`. The `MountID` property identifies a mount owned by Rynit. Use `rynctl enable --now srv-cache.mount` to start it now and include it in the default boot target. Unit names are conventional labels. The `Where=` value determines the filesystem path.

Use a paired `.automount` to defer the backing filesystem until path access. [Automount unit reference](automounts.md)

The opt-in native fstab mode generates mount and automount units from local filesystem entries during graph loading. [Native fstab reference](fstab.md)

- `What=` specifies the source. Use an absolute block-device path, an identifier such as `UUID=` or `PARTUUID=` supplied by udev, or the source expected by the filesystem. Device aliases must already exist when the unit starts. Declare any prerequisite device or unlock service explicitly.
- `Type=` names a kernel filesystem driver. Common kernel mount flags include `ro`, `nosuid`, `nodev`, `noexec` and `noatime`. Other options are passed as kernel filesystem parameters. `Options=bind,ro,nosuid,nodev,noexec` creates a restricted directory bind. Bind mounts accept an absent `Type=` or `Type=none`.
- `Where=` is a normalized absolute path outside the manager's API directories. The worker creates missing target directories with mode 0755 subject to its umask. Root must own each ancestor and grant write access only to root. Bind sources require existing directories with the same ancestor rules. The unit editor should use real paths for both endpoints.
- `TimeoutSec=` sets the per-worker mount and unmount deadline. The default budgets are 30 seconds to mount and 5 seconds to unmount. If an unmount is busy, release the reference and retry with `rynctl stop UNIT.mount`.

The system manager supervises a short-lived Rust worker for each operation. The worker prepares a detached filesystem, sends its unique kernel mount ID to PID 1, and then attaches it. This allows cleanup after a cancellation without adopting another mount at the same path. Once active, a mount has no persistent worker. Native mount units require Linux 6.8 or later for unique mount IDs. [Linux filesystem mount API](https://docs.kernel.org/filesystems/mount_api.html) · [Unique mount IDs](https://man7.org/linux/man-pages/man2/statx.2.html)

Use one configuration source for a mount point. The existing `local-fs.service` supports `/etc/fstab` for filesystems managed through the distribution tools. Native units manage explicitly declared mount points and reject already mounted targets. Choose the distribution path for helper-based filesystems, file bind mounts, recursive binds or older kernels. Mount workers refuse forced or lazy unmounts, and synchronize through the ordinary kernel unmount path. [Linux unmount semantics](https://man7.org/linux/man-pages/man2/umount.2.html)
