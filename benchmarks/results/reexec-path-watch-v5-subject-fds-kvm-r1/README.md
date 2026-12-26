# Path-watch state and descriptor ownership, Artix KVM r1

## Change

The v5 handoff envelope now captures path-triggered activation state: inotify watch IDs, per-route child and glob labels, terminal-route flags, observed device/inode pairs, and the last-fire monotonic timestamp. Each monitor also records the exact pinned parent and optional directory FD numbers. Validation binds those FDs to the matching `PathSubjectParent` or `PathSubjectDirectory` entries, source token, and unit in the descriptor manifest; missing, duplicate, mismatched, or cross-unit references are rejected.

The compiled graph remains authoritative for path expressions and modes. This section still does not transfer descriptors, rebuild epoll, restore the manager, or enable `rynctl daemon-reexec`.

## Verification

- `cargo test --workspace --offline -- --test-threads=1`: passed, including 116 core tests, 36 manager integration tests, 22 gaming tests, 15 migration tests, CLI tests, compatibility tests, and doc tests.
- `cargo clippy --workspace --all-targets --offline -- -D warnings`: passed.
- `cargo fmt --all -- --check`: passed.
- Path-watch codec tests cover non-UTF-8 labels, truncation at every prefix, invalid route flags/reserved bytes, descriptor ownership mismatch, duplicate FD assignment, and cross-unit state. The checked-in v5 route seed decodes with its manifest owners.
- Live Artix activation suite passed on a current-source release build with debug assertions: manager init 15 ms, target ready 28 ms, orderly shutdown, root read-only, zero managed mounts, QEMU exit 0.
- Dinit recovery passed on the same guest; its recovery marker and serial login were observed, QEMU exit 0.
- The saved linked overlay was rerun through the normal workspace path; activation and Dinit recovery passed again. The observed timing spread is VM run-to-run noise and is not used as a performance result.
- No graphics or GPU test was run, and no GPU passthrough was used.

The saved image is artix-path-watch-v5-subject-fds.qcow2, backed by the unchanged Artix base image. Its kernel and initramfs are stored under `vm/state/installed/artix-path-watch-v5-subject-fds.qcow2/`. Raw serial logs and JSON summaries are in `raw/`.
