# PID 1 memory mapping profile, Artix KVM, r122

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

One current-source Artix x86_64 KVM boot collected `/proc/1/smaps` and `smaps_rollup` after the memory-profile service became ready. The harness verified that all 36 mapping records summed to the kernel rollup, then observed an orderly poweroff, a read-only root filesystem, and no remaining Rynit-managed mounts.

| Metric | Result |
|---|---:|
| PID 1 RSS | 3,432 KiB |
| PID 1 PSS | 2,106 KiB |
| Mapping records | 36 |
| `/usr/bin/rynit` mapped RSS | 1,052 KiB |
| libc mapped RSS | 1,468 KiB |
| libgcc mapped RSS | 104 KiB |
| Heap mapped RSS | 176 KiB |

This is a single VM sample, not a controlled comparison. The process is dynamically linked; mapped RSS includes shared file pages and must not be interpreted as private memory. The data suggests binary/runtime mappings are worth investigating before speculative allocator or data-structure changes. It does not attribute any memory cost to the optional gaming subsystem.

The image identity and per-mapping data are in `profile.json`; the raw serial trace is `guest.serial`. This profile does not measure native hardware behavior or establish a performance improvement.
