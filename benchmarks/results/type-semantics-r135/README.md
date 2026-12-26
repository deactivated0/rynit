# `Type=simple` and `Type=exec` runtime validation, r135

The system PID 1 path now preserves the readiness distinction between these service types. A `simple` start is accepted after the manager forks the process; an `exec` start waits for successful `execve`. If a simple child later fails its `execve` or child-side setup, PID 1 observes and reaps it as a service failure without retroactively changing the already accepted start request.

## Verification

- `cargo test --locked --release --workspace`: passed.
- `cargo clippy --locked --release --workspace --all-targets -- -D warnings`: passed.
- `cargo fmt --all --check`: passed.
- `python3 -m unittest discover -s benchmarks -p 'test_*.py'`: 28 passed.
- The new `type-semantics` Artix guest suite ran with system PID 1. It verified that a missing executable returns success from a `Type=simple` start and that PID 1 subsequently reports/reaps the failed service; a missing executable returns failure from a `Type=exec` start; a requiring service is not run after that `Type=exec` failure; and a successfully executed foreground program is active before its start request returns. The test target and shutdown completed with `shutdown_forced=false`, root read-only, no managed mounts, and QEMU exit 0.
- The same current-source image passed the full smoke target and orderly poweroff (`shutdown_forced=false`, root read-only, zero managed mounts, QEMU exit 0).
- The preserved Dinit recovery entry reached its recovery-ready marker and serial login; QEMU exited 0.
- The disposable `r135` linked QCOW2 overlay passed `qemu-img check`. It remains under `/tmp`; the Artix base image and host boot configuration were not modified.

The VM used Artix kernel `7.3.8-artix1-1`, KVM, four host-passthrough vCPUs, 4 GiB RAM, and VirtIO storage. Raw serial traces and JSON summaries are retained here. `input-hashes.txt` records source, executable, kernel/initramfs, and image hashes. The small measured startup values are correctness-run diagnostics only, not boot-performance benchmarks.

## Limits

This validates the two service types on the current Artix/KVM image and the current host kernel. Cross-kernel validation, broader process-setup failure cases, and compatibility behavior outside the tested directives remain release work.
