# Gaming cgroup stress checks in Artix KVM (r123)

The current `rynit-gaming` package was exercised in a disposable Artix KVM overlay based on the r123 debug-audit image. The test target completed with QEMU status 0, orderly shutdown, a read-only root filesystem, and no managed mounts left behind.

The guest serial trace records successful checks for:

- Per-launch CPU and I/O weights, `memory.low`, and explicit `memory.max` profiles.
- Game ID validation, allowed-CPU checks, cpuset confinement after a child changes affinity, and physical-core topology selection for the VM's exposed CPUs.
- Explicit GameMode composition and fail-closed behavior when the requested integration is missing.
- Memory-cgroup OOM containment and cleanup after normal exit, crashes, detached descendants, cancellation, quit, and forced kill.

The same guest run made 120 alternating paired launches of `/usr/bin/true` directly and through `rynctl gaming run` with gaming disabled. The median added launcher time was 0.648 ms, the mean 0.657 ms, and P95 0.744 ms. The benchmark checked `/proc` afterward and failed if any `rynit-gaming` process remained. This is a process-launch measurement; it does not measure idle wakeups, Steam startup, or frame times. The final JSON sample is preserved in the serial trace.

Boot measurements from this synthetic target were manager initialization 26 ms and target readiness 62 ms. These are test-boot timings, not game-performance measurements. QEMU exposes virtual CPUs and no physical RX 590; FPS, frame-time, latency, Steam/Proton compatibility, and GPU power-profile effects remain unmeasured.

The inactive design has no persistent broker when no game launch is active. The r123 current-source Artix KVM run measured disabled launcher overhead at 0.648 ms median, 0.657 ms mean, and 0.744 ms P95; this measures process-launch cost only, not system-wide idle CPU or game performance. Earlier comparisons remain in [the current-source comparison](../gaming-topology-r1/README.md#current-source-revalidation) and [disabled-path study](../gaming-off-overhead-r53/README.md).
