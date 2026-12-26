# PID 1 syscall tracing for the release 14–15 boot comparison

The Artix KVM guest exposes tracefs raw syscall entry and exit events. The diagnostic bootstrap enables them for PID 1 before the manager handoff. A report process stops tracing after all three shared workers respond and exports the trace over a second serial port. The harness rejects traces with a missing completion marker or nonzero ftrace overrun, commit-overrun or dropped-event counters. This is intrusive instrumentation; it is not a replacement for the untraced [60-pair comparison](../README.md). The guest had no `perf`, `strace` or `bpftrace` installed. Trace facility probe

In ten paired traced boots, release 14 is labeled `candidate` and release 15 is `reference`. All pairs completed. The analyzer clips events to the recorded manager-entry-to-workload-ready interval, using the guest monotonic trace clock and boottime timestamps; these guests were not suspended. It found one unmatched event in each boot at the interval boundary, as PID 1 can be inside a syscall when the report stops tracing. Raw traces and samples · Syscall summary · Pilot run

In each trace, seven `recvfrom` calls requested eight bytes with flags zero and returned EOF. The traces show this pattern following process creation. Their median summed elapsed time was 16.34 ms for release 14 and 20.14 ms for release 15; the median paired new-minus-old difference was 2.57 ms. The wall time includes time the process was blocked or descheduled, and tracing changes scheduling and execution. The pattern is consistent with the exec-status handshake in [Rust's Unix process implementation](https://github.com/rust-lang/rust/blob/main/library/std/src/sys/process/unix/unix.rs), but the syscall signature alone does not prove its identity or establish why the two releases differ. Child processes were not traced.

This identifies a concrete responsiveness concern to investigate: the current `Command::spawn` path synchronously waits for child exec status while PID 1 is handling a start. Any replacement must preserve accurate exec failure reporting, pidfd/reaping ordering, timeouts, cgroup cleanup, and all service readiness semantics. No production launch behavior changed as part of this diagnostic.

```sh
vm/lab.py --timeout 90 deploy --refresh-fixtures --compare-guest \
  --compare-candidate vm/state/packages/artix.cgroup.r14/rynit-0.1.0-14-x86_64.pkg.tar.zst \
  --linked --base vm/state/artix.launch-cleanup-r15.qcow2 \
  --output vm/state/artix.trace-r15.qcow2
python benchmarks/compare.py --builds --trace --pairs 10 --timeout 60 --image vm/state/artix.trace-r15.qcow2
python benchmarks/trace_syscalls.py benchmarks/runs/compare-RUN_DIRECTORY
```
