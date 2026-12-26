# Gaming cgroup memory protection in Artix KVM

Rynit `rynit-gaming 0.1.0-3` was built in an Artix guest and tested on the disposable image `vm/state/artix.gaming-memory-r41.qcow2`. The guest delegated CPU, I/O and memory controllers. No host service, init, or boot configuration was changed.

The lifecycle test verified that balanced uses `memory.low=0`, performance uses `min(MemTotal/32, 256 MiB)`, and latency uses `min(MemTotal/16, 512 MiB)`. Values are rounded down to the kernel page size. It checked cgroup files directly along with CPU/I/O weights, invalid IDs, failed launches, crashes, detached descendants, cancellation of one launch without killing a sibling, and cgroup cleanup. The guest exited cleanly with `RYNIT_GAMING_TEST_COMPLETE`.

The image's complete smoke suite passed, including the latency-profile memory setting, and Dinit recovery reached its console login. JSON summaries, raw serial logs, and the built package are retained here.

The initial R40 integration attempt failed because the kernel rounded `memory.low` down to a page boundary. That failed trace is retained under `failed/`; Rynit and the guest expectation now align to the runtime page size, and the R41 test passed.

This is only a cgroup configuration/lifecycle check. `memory.low` is best-effort protection subject to ancestor limits and sibling overcommit; it is not a hard memory cap. This VM test does not measure FPS, frame times, input latency, or physical GPU behavior. Resource-manager coordination and topology-aware placement remain open.
