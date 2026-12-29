# Gaming broker shutdown admission fix, r128

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The root gaming broker now removes its socket listener from epoll on SIGTERM, SIGINT or SIGHUP. It also checks a queued listener event against the shutdown state, preventing new game launches from entering cgroups while existing cgroups are drained.

## Verification

- `cargo test --locked --release -p rynit-gaming`: 20 passed.
- `cargo fmt --all --check`: passed.
- `cargo clippy --locked -p rynit-gaming --all-targets -- -D warnings`: passed.
- The later full-workspace release Clippy run initially exposed a dead-code warning for the test-only `rynit::graph_cache::fingerprint` helper. It is now compiled only for tests; the full release workspace Clippy run passes with warnings denied.
- The patched `rynit-gaming` binary was installed into a disposable linked overlay based on the Artix r69 gaming image. Guest package identity remained `rynit-gaming 0.1.0-14`; the overlaid executable hash is recorded below.
- The Artix `gaming-lab.target` lifecycle suite completed successfully: target ready, `shutdown_forced=false`, root read-only, zero managed mounts, QEMU exit 0. Its 120 disabled-launch samples recorded 0.626 ms median, 0.632 ms mean and 0.697 ms P95. This is launch overhead, not game frame-time evidence.
- The same image then booted the preserved Dinit entry through `DINIT_RECOVERY_READY` and a serial login prompt; QEMU exited 0.
- `qemu-img check` passed on the linked test overlay before the gaming and Dinit test boots.

The artifacts retain staging, gaming setup/test and Dinit serial traces plus machine-readable run summaries. The VM used Artix kernel `7.3.8-artix1-1`, four host-passthrough vCPUs, 4 GiB RAM, VirtIO storage and KVM. Input image, boot artifact, source and executable hashes are recorded in `input-hashes.txt`; the disposable overlay itself remains in `/tmp` and is not part of the evidence package.

## Source and image hashes

| Artifact | SHA-256 |
|---|---|
| `crates/rynit-gaming/src/main.rs` | `c82d3dfce5894c5f384ae084858156319f85ad848bf51df9d70ee2614f27f141` |
| Patched `rynit-gaming` release executable | `fa36c22656d93e53d5253223236b2e779e1f15637414f056df5d02bd1dc1f58d` |
| Artix r69 base image | `e2f197b7755d391d3031a8da427720694c325bedf4f6383bd1a9af2d61bd7743` |

This validates the broker change and existing gaming lifecycle in an Artix VM. It does not measure physical Radeon performance or FPS.
