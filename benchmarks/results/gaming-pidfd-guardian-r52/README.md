# Event-driven gaming cgroup guardian (Artix KVM r52)

This report verifies unexpected launcher death and nested cgroup cleanup in an isolated Artix x86_64 KVM guest. It contains no game performance or physical GPU measurements.

## Results

- The in-guest package build installed `rynit-gaming 0.1.0-6`. The base package checks passed 56 library tests and 21 manager integration tests plus the other workspace package suites. The four local gaming crate tests passed.
- Before starting a game, the launcher starts an out-of-cgroup guardian and waits for an explicit readiness byte. The guardian watches a pidfd through epoll and does not poll.
- If the launcher dies unexpectedly, the guardian uses `cgroup.kill` where available. Its fallback recursively enumerates cgroup members, signals them through pidfds, and waits for process and cgroup events before removing the now-empty cgroup tree.
- The Artix test moved the game process into a nested cgroup, force-killed the launcher with SIGKILL, and verified both the game process and cgroup tree disappeared. It also passed SIGTERM/SIGQUIT cancellation, sibling isolation, crash and detached-descendant cleanup, profile settings, and orderly shutdown.
- The gaming suite, Rynit smoke boot, and Dinit recovery boot all exited QEMU with status 0. Normal shutdown was not forced; root returned read-only and no managed mounts remained.
- The deploy log records clean qcow2 checks for the overlay and published image.

These are lifecycle and cgroup policy checks only. They do not measure FPS, frame times, input latency, Radeon RX 590 behavior, or coordination with a physical desktop resource manager. The guardian requires Linux pidfd support.

## Artifacts

- Raw serial traces and structured summaries are retained as `*.serial` and `*.json`.
- `packages/` contains the seven exported package artifacts from the in-guest build.
- The linked VM image remains at `vm/state/artix.gaming-guardian-nested-r52.qcow2`, backed by `vm/state/artix.gaming-guardian-r51.qcow2`; it is not duplicated here.
