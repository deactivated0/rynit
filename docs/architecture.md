# Architecture

Rynit is the final userspace PID 1. The guest bootloader selects `/usr/bin/rynit` with `init=` and leaves the Artix Dinit entry available separately. The system manager prepares Linux API filesystems and starts the configured target. A separate `--user` process uses the same supervisor, registers as a child subreaper, and can run under an ordinary user account.

## Supervision

One event loop dispatches the child-exit signal stream, one timer fd, the control listener, client jobs, notification sockets, log pipes and cgroup drain events. It reads bounded batches. The timer is disarmed with no pending deadline. IPC clients wait on a socket for start, stop and restart completion. `--no-block` acknowledges that the manager has queued the operation.

The child establishes a new session, enters its service cgroup, optionally switches numeric UID and GID after clearing supplementary groups, sets `no_new_privs` by default, restores its signal mask, then executes. The parent retains a Linux pidfd when the kernel supports it. A `waitid(WNOWAIT)` peek holds the exited leader's numeric PID while Rynit terminates the old process group. A second `waitid` reaps the exit. The same reaper handles adopted descendants. This permits stable signal delivery. The fork-based simple and asynchronous exec-confirmation launch paths use `clone3(CLONE_PIDFD)` when the kernel permits it, receiving the pidfd atomically with the child. A denied or unsupported clone3 call is cached and falls back to `fork`; the manager then opens a pidfd before returning to event dispatch, so the child cannot be reaped or its PID reused during that handoff. A 30-pair Artix KVM primitive benchmark measured clone3 at a 67.327 µs median per launch versus 73.766 µs for `fork()` plus `pidfd_open()`, with a paired median difference of −7.101 µs (95% median-rank interval −9.183 to −5.782 µs). This covers process creation, pidfd acquisition, exit, `waitpid`, and close; it establishes no service-start or boot-time gain. [Method, raw samples, and scope](../benchmarks/results/clone3-pidfd-artix-r1/README.md). System PID 1 uses asynchronous exec confirmation by default for non-simple services, hooks, and storage workers. It forks a child and registers a nonblocking close-on-exec status pipe with epoll before child setup begins. Successful exec closes the pipe; setup or exec failure reports errno. The service remains in `Starting` and its deadline remains active until confirmation. `rynit.launch=sync` on the kernel command line retains the synchronous compatibility path. The manager is single-threaded at this fork boundary and holds no runtime locks. Mount workers still report operation completion through their separate reply protocol. An older matched Artix workload found no clear readiness-time improvement for the optional async path; it predates the current default and does not validate this source release. [Earlier paired launch results](../benchmarks/results/async-launch-r30/README.md)

The supervisor keeps children in their cgroups through startup, execution, timeout, stop and cleanup. It sets `pids.max` per service and uses `cgroup.kill` plus `cgroup.events` to clear descendants. On kernels or user sessions without writable cgroup v2, it falls back to process groups. Those groups can only cover descendants that stay in the original session. Status identifies the cgroup path and reports CPU and task counters where the kernel exports them.

Repeated `ExecStartPre=` commands run as separately tracked direct children in order. They use the same cgroup as the main service when system cgroup v2 is available, or the service's isolated process group otherwise, and share the main command's startup deadline. The manager drains pre-start descendants before advancing, blocks the main command after a hook failure, and routes stop and timeout events through the normal child-reaping loop.

Repeated `ExecStartPost=` commands run after the main command has launched but before readiness is published. They share the startup deadline, join the live service cgroup when one exists, and are cancelled on stop or startup failure. Hook failure terminates the main process; a main-process exit during post-start work is held until the hook lifecycle is resolved so readiness cannot be reported for a dead service.

Repeated `ExecStopPost=` commands run only after the main process and its cgroup have drained. Each hook is a tracked child with an isolated service cgroup where available. The ordered sequence shares the stop deadline, records hook failures in the unit result, and finishes before stop jobs or dependent shutdown progress.

Forking services keep the launcher’s cgroup and log streams through a successful handoff. PID 1 opens a pidfd, verifies cgroup membership and uses wait-by-pidfd to establish parentage before replacing the service’s main process. After handoff, the pidfd and cgroup replace the launcher's numeric process-group identity for signaling. [Forking service reference](forking.md)

Mount jobs run in short-lived system workers. They prepare filesystems out of process, report the detached mount's unique ID on a bounded pipe, and then attach it. PID 1 tracks ownership across reloads and starts clean unmount jobs after hard dependents have drained. A failed unmount retains the existing ID so a retry still checks the same mount. [Mount unit reference](mounts.md)

Automount setup adds a kernel notification pipe to epoll and retains a control descriptor to the autofs root. Operations on the underlying mount reuse the supervised mount worker. Expiry uses a separate worker quota so workers waiting for expiry results cannot occupy the unmount slots needed to finish the operation. [Automount unit reference](automounts.md)

## Scheduling and reloads

Unit files compile into in-memory adjacency lists indexed by sorted service name. A topological pass detects cycles. Walking the graph in reverse assigns each unit the estimated cost of its longest downstream path. A priority heap dispatches eligible units, and the guest CPU count supplies a bounded default startup concurrency. `rynit.jobs=N` overrides it for an experiment. Readiness, exit or timeout events release ordering edges. A distinct reverse index propagates hard dependency loss.

System boot starts the configured target and its dependency closure. The readiness marker requires hard dependencies to report ready. An exec unit reaches readiness after successful exec. An application that needs to finish initialization should use `Type=notify` or `Type=oneshot`. A CONSOLE login prompt is measured separately by the VM runner.

Reload reads and validates a complete candidate graph first. It remaps live identities by name after validation and rebuilds its scheduling indexes. A changed or removed live definition causes the transaction to fail. Stop the unit first to change its active configuration. The manager stores system boot settings in `/var/lib/rynit/boot.conf` with a same-directory atomic rename and filesystem synchronization.

`ExecReload=` runs as a separately tracked child in the service cgroup, with the main PID exported in its environment. The manager handles its exit and deadline through the same epoll and timer paths as other jobs. A failed or timed-out hook does not stop the main service. When no hook is configured, `reload` sends SIGHUP through a pidfd where available. `reload-or-restart` uses the configured hook, or restarts when none exists; an inactive service is started. [Earlier reload CLI results](../benchmarks/results/reload-cli-r74/README.md)

## IPC and logging

```mermaid
flowchart LR
    client["rynctl, rynlog, rynalyze"] -->|"Local authenticated IPC"| manager["Rynit manager"]
    translator["Optional systemctl translator"] --> client
    manager -->|"Exec and lifecycle"| service["Services and short-lived workers"]
    service -->|"Readiness and captured output"| manager
    logger["Optional rynlogd"] -->|"Log cursor requests"| manager
    logger --> archive["Local archive"]
    logger -->|"Explicitly configured"| syslog["Local syslog socket"]
```

The control protocol uses Unix `SOCK_SEQPACKET` and a version marker. Kernel peer credentials authenticate both ends. The system socket is accessible to root and the per-user socket is accessible to its owner. A request fits in 1 KiB and a reply fits in 60 KiB. An upper limit of 32 client jobs and per-connection timeouts bound retained control work. When `accept(2)` reports file-descriptor or system-memory exhaustion, PID 1 temporarily removes listener readability from epoll and schedules one retry through its existing timerfd after 250 ms. This prevents a queued connection from keeping a level-triggered event loop runnable while resources remain exhausted. Readable events drive subprocess output capture. Each stream has a line limit and a token budget, and the manager keeps a fixed number of recent records. Console services write to the configured console directly. Log followers wait on the control socket for a newer sequence. The optional `rynlogd` process consumes the bounded stream and handles all persistent writes, rotation and recovery outside PID 1. [Logging guide](logging.md)

The timeline describes the most recent activation of each unit. Take a report immediately after readiness for boot-only measurements. Kernel, initramfs and firmware timing need additional instrumentation. The lab currently measures guest manager time and separate host observations of guest serial markers.

The [R1 specification](ipc.md) describes packet framing and command arguments.
The [privacy reference](privacy.md) describes data collected by the manager
and optional helpers.

## Comparison and design choices

Dinit's process and scripted service types, explicit dependencies, and pipe readiness provide a useful baseline for Rynit's exec and notification states. [Dinit service manual](https://davmac.org/projects/dinit/man-pages-html/dinit-service.5.html)

s6 uses a persistent supervision tree and s6-rc compiles dependency information offline. A future cached Rynit graph can be evaluated against its current validated in-memory graph using the same workload. [s6 supervision](https://skarnet.org/software/s6/) · [s6-rc](https://www.skarnet.org/software/s6-rc/index.html)

runit's three-stage boot and shutdown and OpenRC's runlevel graph make useful reference points for the size and fault boundaries of the manager. [runit](https://smarden.org/runit/) · [OpenRC user guide](https://github.com/OpenRC/openrc/blob/master/user-guide.md)

systemd documents parallel boot toward dependency targets and distinct startup phases. Rynit's target marker and CLI follow the familiar operational shape with a smaller unit vocabulary. [systemd boot architecture](https://www.freedesktop.org/software/systemd/man/latest/bootup.html)
