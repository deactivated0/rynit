# Path-watch descriptor inventory, Artix KVM r1

## Scope

The descriptor manifest is now wire version 2. It records path-watch parent and optional directory descriptors under the same activation source token and unit as the inotify descriptor. Validation rejects path descriptors without a matching activation watch and rejects descriptors that claim a different unit. The corresponding focused manifest tests pass, and the live path-glob manager integration test passes with debug descriptor auditing enabled.

This is still an inventory and codec audit. Path-watch route state is not serialized, descriptors are not transferred across `execve`, and Rynit does not implement `daemon-reexec`.

## Artix guest evidence

- Guest: Artix x86_64, QEMU/KVM, VirtIO disk/network, copied base image, disposable linked QCOW2 overlay. The workspace base image was not modified.
- The current workspace Rynit release binary was built on the host with release debug assertions and installed directly into the disposable guest by `vm/lab.py deploy`. No PKGBUILD was rebuilt in this run.
- Activation suite: passed. Manager initialization 14 ms, activation target ready 27 ms, orderly poweroff, root read-only, zero managed mounts, QEMU status 0.
- Dinit recovery on the same image: passed; recovery marker observed, QEMU status 0.
- The saved repository overlay was then booted again through the normal lab path: activation passed (manager initialization 176 ms, target ready 563 ms) and Dinit recovery passed. These timings vary substantially between runs and are retained only as smoke evidence, not performance measurements.
- No graphical or GPU test was run. No GPU passthrough was used.

The preserved image is artix-path-fd-manifest-v2.qcow2, a linked overlay backed by the unchanged Artix base. Its kernel and initramfs are under `vm/state/installed/artix-path-fd-manifest-v2.qcow2/`.

## Verification

`cargo test --workspace --offline -- --test-threads=1` passed all workspace tests. A preceding parallel run had one user-manager readiness timeout; that specific test passed immediately when rerun alone, and the complete serialized suite then passed. The path-watch manifest focused tests passed 32/32, the dedicated live path-glob manager test passed, and workspace `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all -- --check`, and the 33 Python lab-harness tests passed.

Guest serial logs and JSON summaries are in `raw/`. `SHA256SUMS` covers the deployed Rynit executable, overlay, boot files, and relevant source and harness files.
