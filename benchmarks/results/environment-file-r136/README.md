# `EnvironmentFile=` Artix PID 1 validation, r136

The Artix guest test verified environment-file handling in Rynit as system PID 1.

## Result

- Two root-owned files applied in order; the second file overrode the first.
- Inline `Environment=` overrode both files.
- A quoted value containing a space reached the service intact.
- A missing file with the optional `-` prefix did not prevent startup.
- A missing required file failed the service, and its `ExecStart` command did not run.
- The test target powered off with `shutdown_forced=false`, root read-only, zero managed mounts, and QEMU exit status 0.
- The refreshed image also passed the full smoke target and Dinit recovery entry.
- The deployment and tests used disposable linked overlays; the Artix base and host boot configuration were not modified.

The VM used Artix kernel `7.3.8-artix1-1`, KVM, four host-passthrough vCPUs, 4 GiB RAM, and VirtIO storage. Serial traces and JSON summaries are retained here. Timing fields are correctness-run diagnostics, not performance results.

## Limits

This run covers root-owned environment files and missing-file handling on this Artix image. Broader permission/error cases and cross-kernel testing remain.
