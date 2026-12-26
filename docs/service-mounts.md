# Private service mounts

System services can request their own Linux mount namespace. Rynit creates
it in the child before setting service credentials or installing seccomp.
It marks the inherited mount tree private in both directions. Existing
mounts remain visible, and later mounts and unmounts are local to their
namespace. Order a service after the mount units it needs. In particular,
activate backing mounts before starting services that use private mounts.
[Linux mount namespaces](https://man7.org/linux/man-pages/man7/mount_namespaces.7.html)

```ini
[Service]
ExecStart=/usr/bin/example-worker
User=65001
Group=65001
PrivateTmp=yes
ReadOnlyPaths=/etc /usr /var/lib/example/catalog
```

| Directive | Effect |
| --- | --- |
| `PrivateMounts=yes` | Creates the namespace with private mount propagation. |
| `PrivateTmp=yes` | Implies private mounts and installs separate empty tmpfs instances on `/tmp` and `/var/tmp`. Each allows up to 64 MiB and 16,384 inodes, with mode `1777` and the `nodev,nosuid` flags. |
| `ReadOnlyPaths=` | Lists up to 16 existing directories to recursively bind read-only in the namespace, including nested mounts. A nonempty list implies private mounts. Quote paths that contain spaces. |

`PrivateTmp` and `ReadOnlyPaths` imply isolation even if `PrivateMounts=no`
is present. Entries at or below either private temporary directory conflict
with `PrivateTmp`. A parent such as `/var` can be read-only while the new
`/var/tmp` mount remains writable. Rynit resolves mount targets through
descriptors, rejects symlinks and checks that ancestor directories are root
owned and writable only by root.
[Linux recursive mount attributes](https://man7.org/linux/man-pages/man2/mount_setattr.2.html) · [Linux tmpfs limits](https://docs.kernel.org/next/filesystems/tmpfs.html)

`ReadOnlyPaths` requires `NoNewPrivileges=yes` and a service without
`CAP_SYS_ADMIN`. For a root service, specify an explicit capability bounding
set that excludes it. An empty `CapabilityBoundingSet=` is valid. Rynit
changes into `WorkingDirectory` after arranging the mount view and setting
credentials. A failed mount, directory change, or namespace operation fails
the launch before exec.

These controls apply to the service's mount view and the processes that
inherit it. Backing files remain shared through any other writable aliases.
The same process and capability trust rules apply to other namespaces and to
descriptors deliberately supplied to the service. Use dedicated service UIDs
when services should be isolated from other processes. `PrivateMounts=yes`
alone leaves the configured capabilities in effect.

The feature is available to the system manager. The temporary filesystems
and recursive read-only views use the newer Linux mount API. If the needed
kernel facilities are unavailable, the manager reports a failed launch.
Recompile pre-r26 binary graphs to use the current cache format. Older caches
fall back to text. [Artix guest validation](../benchmarks/results/namespace-r26/README.md)
