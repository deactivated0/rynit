# Nonblocking gaming broker validation (r145)

The gaming broker now accepts launch clients with nonblocking sockets, stores each bounded request in its own epoll source, and closes incomplete requests at a 500 ms deadline. `epoll_wait` uses the nearest client deadline as its timeout; there is no periodic polling. Request-expiry and shutdown cleanup use fixed 32-entry stack arrays, matching the maximum number of pending clients and avoiding per-loop heap allocations.

## Artix KVM test

The `rynit-gaming 0.1.0-21` package was built and installed inside Artix using `vm/lab.py deploy --build-in-guest --with-extras gaming --linked`. The test ran on a disposable linked QCOW2 chain from the Artix r71 desktop base, with four host-passthrough vCPUs, 4 GiB RAM, VirtIO storage/network, and Artix kernel `7.3.8-artix1-1`.

The gaming integration test started an unprivileged game that opened and held an incomplete broker request. While that connection remained open, a second valid game launch completed in **15 ms** according to the guest test's millisecond clock. The test then waited for the incomplete request deadline, confirmed the broker did not enter a failed state, and completed the existing gaming cgroup, affinity, OOM containment, signal cancellation, and cleanup checks. The run reached `RYNIT_GAMING_TEST_COMPLETE` and powered off with `shutdown_forced=false`, root read-only, and zero managed mounts.

The same package image booted the preserved Dinit recovery environment and reached `DINIT_RECOVERY_READY`. Both QEMU reports exited with status 0. Serial logs and JSON results are retained beside this README.

Current-source checks passed: all 171 workspace tests, Clippy for all workspace targets with warnings denied, formatting, and shell syntax for `vm/guest-gaming-test.sh`. The gaming crate contains 22 unit tests, including partial, truncated, oversized, and complete request parsing.

`input-hashes.txt` records the exact source, package build inputs, and temporary linked QCOW2 chain hashes. `image-info.json` records that chain; the images themselves remain in the task's temporary `/tmp` state and are not copied into this evidence directory. `package-hash.txt` and `SHA256SUMS` verify the exported package and retained evidence.

## Limits

The 15 ms value is one adversarial VM launch observation, not a statistical latency benchmark. Kernel wakeup tracepoints, physical game frame times, and Radeon GPU behavior were not measured. Physical GPU results require native execution or suitable GPU passthrough.
