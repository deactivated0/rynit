# Artix package validation: 1.0.0-2

**Date:** 2026-12-28  
**Source:** Rynit workspace commit `6553580f726b7a7c498d80122bd97452eda9047e`  
**Package recipe:** `packaging/artix/PKGBUILD`, `pkgrel=2`

## Build and package checks

The three split core packages (`rynit`, `rynit-tools`, and `rynit-services`)
were built from the source commit above inside an Artix x86_64 guest. The
guest used QEMU 11.1.3 TCG with four vCPUs and 4096 MiB. The base image was
`vm/state/artix-execreload-fix-validation-20261228.qcow2`, SHA-256
`810a6ae0f03586b90de3806bb1df62ac18cb4ac14344d75bd634d4342cd0a217`.

All three archives were created as version `1.0.0-2`, passed `makepkg` checks,
and installed together with `pacman -U`. The package check ran 339 Rust tests
with no failures, including all 54 manager integration tests; shell completion
checks passed. The manager test verified that status and properties omit an
inline service environment value, normal `cat` retains its original output,
and `cat --redact` replaces the value.

The package deployment completed with QEMU status 0 and no deployment error.
The installed Rynit then booted as PID 1, reached `smoke.target` and the
serial login prompt, and shut down cleanly with a read-only root and no
managed mounts remaining. A separate boot selected the preserved Dinit
recovery entry and reached its recovery marker and serial login. Both runs
used TCG. Their elapsed times are functional diagnostics, not benchmark data.

## Package archives

The built archives are kept locally on Games2 under
`vm/state/packages/artix-rynctl-redact-r2/`; they are not committed to the
source repository. Their SHA-256 checksums are:

| Archive | SHA-256 |
| --- | --- |
| `rynit-1.0.0-2-x86_64.pkg.tar.zst` | `9b2a3ddca5cb7255130b1315d2878ece63b6fa0dd3e664b87ec75cda7c6e5de9` |
| `rynit-services-1.0.0-2-x86_64.pkg.tar.zst` | `d136d1ccf91c703db4803206827723ce288f84d3f97f101060351a661b1499b0` |
| `rynit-tools-1.0.0-2-x86_64.pkg.tar.zst` | `c57641108cb164f9680db278431e057da785086bbd874d9605402c84e3cbbdb0` |

The installed test image is the linked QCOW2
`vm/state/artix-rynctl-redact-r2.qcow2`; it uses the base image named above.
Deployment and export serial logs and JSON summaries are retained under
`vm/state/artix-rynctl-redact-r2-*` on Games2. `qemu-img check` reported no
image errors.

No KVM performance benchmark, GPU test, GPU passthrough, or physical hardware
test was performed.
