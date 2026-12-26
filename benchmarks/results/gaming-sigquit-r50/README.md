# Gaming launcher cancellation and cleanup (Artix KVM r50)

This report verifies the optional gaming cgroup launcher in an isolated Artix x86_64 KVM guest. It contains no game performance or physical GPU measurements.

## Results

- The in-guest package build installed `rynit-gaming 0.1.0-4`. The base Artix package check passed 56 library tests and 21 manager integration tests, plus all other workspace package suites. The local gaming crate suite passed all four tests.
- The gaming integration suite passed balanced/performance/latency cgroup settings, delegated CPU/I/O/memory checks, invalid game IDs, launch failure, game crash, detached descendant cleanup, sibling isolation, and cancellation via SIGTERM and SIGQUIT.
- The SIGQUIT case verified that the game process and its launch cgroup were gone when the launcher returned; a separate concurrent sibling remained alive during the SIGTERM cancellation check.
- The gaming activation target exited QEMU with status 0 and shut down without forced termination, with the root filesystem read-only and no managed mounts remaining.
- The same image passed the normal Rynit smoke boot and reached the Dinit recovery console login; both QEMU runs exited with status 0.
- The deploy log records clean qcow2 checks for the overlay and published image.

These are lifecycle and cgroup policy checks. They do not measure FPS, frame times, input latency, Radeon RX 590 behavior, or conflicts with a physical desktop resource manager. SIGKILL of the launcher itself cannot run its cancellation handler.

## Artifacts

- `*.serial` and `*.json` contain raw serial traces and structured summaries.
- `packages/` contains the exported package artifacts from the in-guest build.
- The linked VM image remains at `vm/state/artix.gaming-quit-r50.qcow2`, backed by `vm/state/artix.last-day-r49.qcow2`; the image is not duplicated here.
