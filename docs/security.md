# Threat model

The kernel, bootloader, root administrator, and code explicitly configured to run as root are trusted. A compromised root service with broad capabilities can change the same system state as PID 1. Rynit protects its control protocol from ordinary local users and treats service output, malformed frames and excessive child activity as untrusted input.

- System IPC uses mode `0600` and accepts root peer credentials. Users get a separate socket under their private `$XDG_RUNTIME_DIR`. When a system Unix listener starts, the manager allows pathname traversal through `/run/rynit/` so clients can reach explicitly exposed service sockets. Only the manager's owner can write to the socket directory. The control socket and lock keep their private permissions. [Socket activation reference](sockets.md)
- Artix KVM now tests both layers of system IPC protection: an unprivileged `rynctl` is denied by the normal `0600` socket mode, then the guest temporarily widens that socket and confirms PID 1 still rejects the non-root kernel peer while root control remains responsive. The test restores the socket mode before continuing and shuts down cleanly. [Raw trace and checksummed report](../benchmarks/results/ipc-peer-auth-artix-r1/README.md)
- The optional `sd_listen_fds` adapter runs with the service's credentials. It verifies listener descriptors, refuses to overwrite unrelated inherited descriptors, and preserves the separate native readiness socket. [Socket adapter configuration](sockets.md#optional-sd_listen_fds-adapter)
- The optional `sd_notify` relay authenticates the foreground daemon's PID and UID through kernel credentials and retains a pidfd for that process. Its abstract socket address is visible inside the guest network namespace and is only a routing identifier. Other processes in that namespace can queue datagrams. Bounded parsing and authenticated forwarding keep those untrusted datagrams out of PID 1. [Notification adapter configuration](notification.md)
- Native mounts run in bounded workers launched by the root system manager. The workers traverse target paths through directory descriptors and reject symlink components and writable ancestors. Each attach records a unique mount ID before committing. Unmount operations check that ID and preserve foreign mounts. [Native mount unit reference](mounts.md)
- LUKS workers open keys only as root-owned regular files in protected directories. They verify device-mapper identity before detaching a recorded mapping, and they reject a mapping that was already active at launch. Root administrators coordinate mapping names across tools. [Encrypted storage](encrypted-storage.md)
- The kernel selects automount requests. Rynit validates the direct autofs packet type and acknowledges its token against a retained control descriptor. The configured mount definition supplies the source and options. Closing the trigger releases waiting accesses through the kernel's catatonic ioctl. [Automount unit reference](automounts.md)
- Forking handoffs use a freshly written PID file in a trusted tmpfs directory, an identity-preserving pidfd, and membership in the launcher's service cgroup. The manager checks that the daemon is an adopted child before treating it as ready or signaling it. [Forking service reference](forking.md)
- The loader checks owner and write permissions on unit directories and their immediate parents. It rejects symbolic links, special files, oversized definitions, traversal in unit names and malformed graphs. The built-in system paths assume trusted root-owned ancestors above `/etc/rynit` and `/usr/lib/rynit`.
- Persistent log archive directories are created with mode `0700`; writer/archive locks and log segments use `0600`. Readers and writers reject pre-existing archive directories with any group or other permission bits set. The archive parent must be owned by the logger account and cannot be writable by group or other users; read and search access to that parent does not grant access to the protected archive. This keeps stored service output readable only by the account that runs the writer. The writer remains separate from PID 1 and starts only when enabled.
- The optional compiled graph inherits that trust boundary. PID 1 checks the owner, size, checksum and dependency indexes of the cache, then checks the selected source metadata for freshness. The checksum detects accidental corruption. Cache integrity against writers with root access relies on the OS and filesystem. [Compiled graph reference](compiled-graph.md)
- Numeric credentials, optional capability and syscall policies, and `no_new_privs` are applied before exec. Notification uses a private inherited fd. The holder can claim readiness and must be part of the service's trust boundary. [Capability directives](capabilities.md) · [Seccomp service profile](seccomp.md)
- System services can isolate mount propagation, use private temporary filesystems, and apply per-directory recursive read-only mounts. The child installs the mount restrictions before changing credentials and entering the service's working directory. [Private service mounts](service-mounts.md)
- A process or log storm encounters per-service task limits when cgroups are available, finite retry budgets, bounded log records and a bounded IPC backlog. The manager can delay a service writer by filling its output pipe under heavy output. Management and other events remain serviced in bounded batches.
- If control-socket `accept(2)` fails with `EMFILE`, `ENFILE`, `ENOMEM` or `ENOBUFS`, PID 1 disables listener readability in epoll and retries after a bounded 250 ms timerfd deadline. This prevents a queued connection from causing a level-triggered busy loop during descriptor or system-memory exhaustion. A host integration test fills a manager launched with `RLIMIT_NOFILE=32`, leaves another connection queued, verifies low CPU-tick growth, releases the clients and confirms control requests still work. This is a host fault-injection result, not a VM result.
- Three Artix KVM snapshot runs drove eight failing units through their six-restart budgets (48 retries per boot), queried PID 1 until the storm settled, and verified stable PID 1 identity and descriptor count with clean shutdown. [Raw traces and checksummed report](../benchmarks/results/supervisor-restart-storm-artix-r1/README.md)
- The host manager integration suite also checks that a service with a one-retry budget remains active when each run exceeds its configured `RestartResetSec=` interval. This verifies stable-run budget reset behavior in the manager test harness; it is not a VM stress result.
- Three more Artix KVM runs combined that restart storm with a 512 MiB allocator under a cgroup `MemoryHigh=256M` / `MemoryMax=768M` limit. Each recorded a positive memory-PSI delta, kept PID 1 responsive with unchanged identity/descriptors, and shut down cleanly; a separate Dinit recovery boot reached serial login. [Raw traces and checksummed report](../benchmarks/results/supervisor-memory-pressure-artix-r1/README.md)
- Artix KVM injects an unsupported unit directive during `daemon-reload`, verifies the exact parser diagnostic and transactional rejection, and confirms the committed graph and active service PID remain intact. Replacing the invalid unit then reloads and activates successfully; shutdown is clean and Dinit recovery remains available on the same base image. [Raw traces and checksummed report](../benchmarks/results/malformed-config-recovery-artix-r1/README.md)
- Artix KVM also holds a tracked service past PID 1’s global shutdown deadline. The manager force-kills it, completes filesystem synchronization and read-only remount, and powers off with no managed mounts remaining. A separate signal-race test verifies PID 1 stays responsive when SIGINT arrives during an accepted SIGTERM poweroff. [Timeout cleanup trace](../benchmarks/results/shutdown-timeout-artix-r1/README.md) · [Signal race trace](../benchmarks/results/shutdown-signal-r116/README.md)
- The release PID 1 entry uses Rust unwinding and catches an unexpected panic at its outer boundary. It writes a fixed diagnostic and enters the same authenticated `sulogin` recovery path on `/dev/console`; it does not resume a manager after a panic. A locked root account stays locked. Allocation aborts and failures that occur while already unwinding cannot be recovered by this boundary. The VM supplies a separate Dinit entry for recovery.

System services can opt in to bounded cgroup v2 delegation with `Delegate=yes`. Rynit retains parent limits, enables only the supported CPU, I/O, memory and process controllers, bounds the delegated subtree to four levels and sixteen descendants, and grants ownership only to the directory and cgroup management files needed by the service. The manager tracks nested processes and removes the empty subtree when the service stops. Kernels without the cgroup v2 depth and descendant limits reject delegated service startup. [Service delegation details](units.md#resource-controls-and-delegation)

Some system calls can still wait on a stalled filesystem, including configuration reads, state synchronization and final filesystem shutdown. The non-cgroup process-group fallback cannot contain a descendant that creates another session. Full process-tree containment therefore requires a unified cgroup v2 hierarchy; these kernel and storage conditions remain explicit platform limits rather than claims of isolation.

The optional gaming cgroup broker accepts non-root clients through a world-accessible Unix socket, authenticates each peer with kernel credentials, bounds request length and client slots, reads requests nonblocking, expires incomplete requests after 500 ms, and treats truncated or stalled requests as rejected input rather than allowing them to terminate the root service or stall other launches. Artix KVM tests cover that recovery path. [r142 evidence](../benchmarks/results/gaming-broker-client-r142/README.md) · [Nonblocking handling r145](../benchmarks/results/gaming-broker-nonblocking-r145/README.md)

## Unsafe Rust and FFI boundaries

Rynit uses safe `rustix` interfaces where they cover the required Linux
operation. Remaining unsafe blocks are concentrated at Linux UAPI calls,
foreign C interfaces, fork/exec setup, and raw file-descriptor ownership
transfers. Each unsafe operation has a nearby `SAFETY` comment, or a `# Safety`
contract for unsafe functions, describing its pointer, lifetime, ABI, or
process-state invariant. Review those comments with any change to the call or
its surrounding ownership flow.

The 2026-12-29 source inventory counted 180 unsafe blocks and 9 unsafe
function/extern declarations across 32 Rust files. All-target, all-feature
Clippy passes with undocumented unsafe blocks and unsafe operations inside
unsafe functions denied. The [audit checkpoint](unsafe-audit-20261229.md)
records the inventory, descriptor-ownership changes, and limits; these static
checks document invariants but do not prove the code sound.

- `BorrowedFd` values created from raw numbers must refer to an open descriptor
  held by another owner for the entire borrow. `OwnedFd::from_raw_fd` is used
  only for a newly returned unique descriptor or an explicit ownership
  transfer; the previous owner must not close it afterward.
- Raw syscall pointers must refer to initialized input or writable output
  storage of the declared Linux C type, and any supplied length must fit that
  storage. C strings remain NUL-terminated and alive through the call.
- The PID 1 fork path relies on the single-threaded manager and keeps the child
  on setup, `execve`, or `_exit` paths. It must not resume event-loop work in a
  child that shares inherited process state.
- Child-exit handling pins the exited leader with `waitid(WNOWAIT)` while it
  kills process-group or cgroup descendants, then reaps that specific child.
  Each event-loop pass handles at most 64 exits; a full batch schedules another
  pass. A host manager regression exercises this with 80 orphaned descendants.
- Exec-confirmation readers require a setup marker followed by close-on-exec
  EOF; errno records and unexpected child exit fail startup. Unit tests cover
  marker ordering, setup/exec errors, early exit, and duplicate markers.
- Dynamically loaded compatibility callbacks are called only while their
  library handle remains open and with arguments matching the documented C
  ABI. Callback implementations validate counts and null pointers before
  traversing caller-provided arrays.

These invariants reduce the unsafe surface and make ownership review local to
each call site; they do not replace tests of failure handling or descriptor
transfer.
