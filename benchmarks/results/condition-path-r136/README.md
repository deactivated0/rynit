# `ConditionPathExists=` Artix PID 1 validation, r136

The Artix guest test exercised path conditions in Rynit as system PID 1. It covered a service with two positive conditions, retry after an unmet condition, a required dependent whose conditionally skipped dependency did not block it, and a negated condition that was checked again on a later start.

## Result

- The dependent completed while the positive-condition service's two paths were absent.
- The conditional service remained unfailed and skipped while both paths were absent and again after only the first path appeared.
- It ran after the second path appeared.
- The negated-condition service ran while its path was absent and skipped after the path appeared on a later start.
- The test target reached readiness and powered off with `shutdown_forced=false`, the root filesystem read-only, zero managed mounts, and QEMU exit status 0.
- The test used a disposable linked overlay based on the Artix r136 image. The overlay and host boot configuration were not modified.

The VM used Artix kernel `7.3.8-artix1-1`, KVM, four host-passthrough vCPUs, 4 GiB RAM, and VirtIO storage. The serial trace and JSON summary are retained here. The measured readiness values are correctness-run diagnostics, not performance results.

## Limits

This verifies these condition behaviors in the current Artix guest and kernel. It does not establish behavior across kernels or every filesystem error and permission case.
