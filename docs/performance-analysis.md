# Boot performance analysis

`rynalyze` reads the active manager's timing and dependency data over the
versioned local control socket. It does not change service definitions.

```sh
rynalyze time [--json]
rynalyze latency
rynalyze blame
rynalyze critical-chain
rynalyze plot > boot.svg
rynalyze graph
rynalyze verify --config /usr/lib/rynit/system --config /etc/rynit/migrated --config /etc/rynit/system
rynalyze security --config /usr/lib/rynit/system --config /etc/rynit/migrated --config /etc/rynit/system
rynalyze overhead
rynalyze bottlenecks
rynalyze optimize
```

`time` reports manager initialization and target readiness relative to manager
entry. Its JSON output includes per-unit start and readiness timestamps.
`latency` lists completed per-unit start-to-ready intervals from longest to
shortest. These intervals include dependency waiting and manager scheduling;
they are not pure process execution times. `blame` ranks those same intervals
and includes observed process-to-reap duration when available. That runtime
measurement includes process creation and reap delay.

`critical-chain` walks the reported target's completed dependency timings.
`optimize` uses that same measured chain to identify units worth reviewing. It
does not edit configuration, change scheduling policy, or declare nonessential
work deferrable. Preserve required readiness semantics when reducing work.
`plot` emits an SVG timeline and `graph` emits Graphviz DOT. `overhead` reads
the current manager's cumulative user/system CPU time, minor/major page faults,
procfs memory, and context-switch counters. CPU time is cumulative over the
manager process lifetime; compare two readings if a time-window delta is
needed. `bottlenecks` prints the kernel CPU, memory and I/O PSI files when
available.

These commands describe the current boot, not a controlled comparison. Compare
repeated boots with the benchmark harness before adopting an optimization;
small single-boot differences are not evidence of a speedup. Firmware and
bootloader durations are included only when a separate platform source provides
them; the manager does not infer those values from userspace timing.

`verify` loads the selected unit directories and validates their definitions,
dependency graph, and optional fstab/crypttab inputs. `security` lists
configuration findings for each service, including root credentials, disabled
`NoNewPrivileges`, direct console access, and missing seccomp, capability, or
mount-namespace restrictions. These are configuration observations, not a
runtime isolation proof; select directories with the same ownership and
precedence rules as the manager before relying on the result.

Both commands ran against the live Rynit PID 1 manager during the Artix KVM
smoke test, followed by orderly shutdown and a Dinit recovery boot. The
retained run records command output and harness reports. [Artix CLI validation](../benchmarks/results/rynalyze-cli-artix-r1/README.md)
