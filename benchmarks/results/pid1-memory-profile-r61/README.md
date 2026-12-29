# PID 1 memory profile r61

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This is a functional memory profile of the production Artix Rynit `0.1.0-61`
package in the disposable `artix.r61.base.qcow2` KVM guest. It is not a
competitive benchmark or a minimal-idle measurement. The guest reached
`memprofile-lab.target`, loaded its mapping reporter, and shut down cleanly.

The run used the repository's QEMU 11.1.3 build with KVM acceleration, host
CPU passthrough, four vCPUs, 4096 MiB RAM, VirtIO storage and networking, and a
115200 baud serial console. `manager_init_ms` and `target_ready_ms` are guest
measurements; the serial marker includes host and console transport latency.

| Measurement | Result |
| --- | ---: |
| PID 1 RSS | 3,684 KiB |
| PID 1 PSS | 2,391 KiB |
| Mapping count | 36 |
| Guest manager initialization | 12 ms |
| Guest target ready | 652 ms |
| Orderly shutdown | Yes; root read-only, zero managed mounts |

The largest PSS groups were the Rynit executable (1,388 KiB), glibc (391 KiB),
`libgcc_s` (104 KiB), heap (212 KiB), and dynamic loader (73 KiB). This profile
does not meet the aspirational `<2 MiB` RSS / `<1 MiB` PSS goals. The service
reporter adds activity to the target and the sample is a single boot, so these
numbers should guide profiling rather than serve as a general idle-memory
claim. The older current-source profile used a different image/build and is
not directly comparable.

The first run exposed a serial-output race: the test guest began poweroff
before the host had received all mapping records. The harness now waits for a
completion marker, acknowledges it over the serial input, and then lets the
guest power off. The successful rerun contains the complete mapping summary
and smaps rollup. The VM harness passed 70 tests; guest shell syntax checks
passed.

The raw serial trace, parsed JSON, and harness test log are in this directory.
The image and scratch overlays remain disposable under `/tmp`; no VM disk was
copied into this repository.

No GPU, game, or passthrough test was run.
