# Gaming broker incomplete-client recovery (r142)

This run hardens the root gaming broker against local clients that connect to its socket and then stop before sending a complete request. Previously, a receive timeout or truncated stream propagated out of the broker event loop and could fail the socket-activated service. The broker now treats expected client-side read failures as a rejected request; other I/O errors still propagate.

## Implementation

`read_broker_request` maps `UnexpectedEof`, `ConnectionReset`, `BrokenPipe`, `TimedOut`, and `WouldBlock` to an invalid request. The broker writes its bounded protocol error and continues the normal event loop. Unit tests cover a truncated request and a stalled request that reaches the read timeout.

The guest integration connects as the unprivileged `ryngame` account, sends a partial `R1\nent` request while leaving the connection open, and checks for the error response. It then checks that `gaming-control.service` returns to inactive rather than failed and proceeds through the regular gaming lifecycle tests. This matters because the root broker deliberately denies UID 0 clients.

## Artix KVM evidence

The `rynit-gaming 0.1.0-19` package was built and installed inside an Artix guest by `vm/lab.py deploy --build-in-guest --with-extras gaming --linked` on a disposable linked QCOW2 image. The VM used the lab defaults (4 vCPUs, 4 GiB RAM, host CPU passthrough, VirtIO disk/network) and Artix kernel `7.3.8-artix1-1`.

The gaming test reached `RYNIT_GAMING_INCOMPLETE_REQUEST_RECOVERED` and `RYNIT_GAMING_TEST_COMPLETE`; its JSON reports orderly shutdown (`shutdown_forced=false`, root read-only, zero managed mounts, QEMU exit 0). The same packaged image then reached `DINIT_RECOVERY_READY` with QEMU exit 0. Serial logs and JSON reports are retained beside this README.

The Rust gaming crate now has 21 passing tests. The full workspace test suite passed with 170 tests, workspace Clippy passed with warnings denied, formatting passed, and `bash -n vm/guest-gaming-test.sh` passed.

`input-hashes.txt` records the source files, linked base chain, and temporary test image hashes while they were available. `image-info.json` records the QCOW2 chain. The package checksum is in `package-hash.txt`.

## Scope

This validates malformed-client recovery and existing cgroup lifecycle behavior in the VM. It does not measure kernel wakeup tracepoints or game frame times. Physical Radeon performance still requires native testing or suitable GPU passthrough.
