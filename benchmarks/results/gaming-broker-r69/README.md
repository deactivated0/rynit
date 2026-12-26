# Socket-activated gaming broker lifecycle: r69

## Configuration

- Artix Linux x86_64 guest, KVM, VirtIO, 12 GiB qcow2 overlay linked to `artix.gaming-guardian-nested-r52.qcow2`.
- Package built inside the guest using the Artix PKGBUILDs; tested `rynit-gaming 0.1.0-14`.
- The optional `gaming-control.socket` starts the root broker on demand. The launcher authenticates its peer with Unix credentials; the broker creates a bounded per-launch cgroup and tracks the launcher with a pidfd.
- The broker/client stream protocol uses explicit newline framing and bounded socket timeouts.

## Results

`cargo check --workspace` and `cargo test -p rynit-gaming` passed (4 tests). The Artix gaming lifecycle test passed with QEMU exit status 0, target readiness at 2,867 ms, synchronized shutdown, a read-only root filesystem at shutdown, and no managed mounts remaining.

The guest checked balanced/performance/latency CPU, I/O and memory settings, page-aligned `memory.low`, invalid game IDs, failed executable cleanup, game SIGKILL cleanup, detached descendants, SIGTERM/SIGQUIT cancellation, launcher SIGKILL recovery, and disabled mode. A paired 120-launch microbenchmark measured disabled-mode median added time of 0.637 ms, mean 0.646 ms and P95 0.720 ms. This one run is an implementation check, not a multi-run performance result and says nothing about game frame times.

The same package image booted through the preserved Dinit recovery path and reached the console login; QEMU exited with status 0.

## Limits

This verifies the optional launch broker and recovery boot in a VM. It does not verify a real Steam/Proton game, desktop-session UX, competition with other resource managers, physical Radeon performance, FPS, frame-time consistency or input latency. The broker is not installed as PID 1 functionality and is inactive when there are no gaming launches.

## Raw evidence

- Gaming VM JSON
- Gaming serial log
- Dinit recovery JSON
- Dinit recovery serial log
- Artix package set
