# Event-driven gaming cgroup guardian (Artix KVM r51)

This report verifies launcher crash cleanup in an isolated Artix x86_64 KVM guest. It contains no game performance or physical GPU measurements.

## Results

- The in-guest package build installed `rynit-gaming 0.1.0-5`. The core package checks passed 56 library tests and 21 manager integration tests plus the other workspace package suites. The four local `rynit-gaming` tests passed.
- Before launching a game, the launcher starts an out-of-cgroup guardian and waits for an explicit readiness byte. The guardian holds a pidfd for the launcher and blocks in epoll; it has no polling loop.
- If the launcher dies unexpectedly, the guardian uses `cgroup.kill` where available. Its kernel fallback recursively enumerates cgroup members, signals them through pidfds, and waits on process and cgroup events before removing the empty group.
- The Artix lifecycle test force-killed the launcher with SIGKILL and verified that the game process and its cgroup disappeared. It also passed SIGTERM and SIGQUIT cancellation, sibling isolation, crash cleanup, detached descendants, profile settings, and clean shutdown.
- The same image passed the Rynit smoke boot and Dinit recovery console boot. All three QEMU runs exited with status 0; normal shutdown was not forced and the root filesystem returned read-only.
- The deployment log records clean qcow2 checks for the overlay and published image.

These are lifecycle and cgroup policy checks only. They do not measure FPS, frame times, input latency, Radeon RX 590 behavior, or coordination with a physical desktop resource manager. The guardian requires Linux pidfd support.

## Artifacts

- Raw serial traces and structured summaries are retained as `*.serial` and `*.json`.
- `packages/` contains the seven exported package artifacts from the in-guest build.
- The linked VM image remains at `vm/state/artix.gaming-guardian-r51.qcow2`, backed by `vm/state/artix.gaming-quit-r50.qcow2`; it is not duplicated here.
