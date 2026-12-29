# Three-pair Rynit unit-timing diagnostic

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../../reading-guide.md).

This separate three-pair run enabled `--unit-timings` on the same image as the 30-pair Rynit/runit comparison. It is diagnostic evidence only; it is not combined with or substituted for the main 30-pair measurements.

| Rynit timing (ms) | Median | Range |
|---|---:|---:|
| Manager initialization | 316 | 314–338 |
| `loopback.service` start | 316 | 314–338 |
| `loopback.service` ready | 971 | 894–1,036 |
| `mounts.service` start | 706 | 666–709 |
| `mounts.service` ready | 1,018 | 962–1,095 |
| `hostname.service` start | 713 | 669–714 |
| `hostname.service` ready | 737 | 692–748 |
| `a.service` ready | 1,022 | 966–1,100 |
| `b.service` ready | 979 | 903–1,045 |
| `c.service` ready | 1,023 | 966–1,101 |
| `getty.service` ready | 1,045 | 988–1,122 |

The timeline shows that PID 1 initialization and later service starts are part of the observed readiness interval. `observed_runtime_us` for `loopback.service` had a 654,581 µs median and for `mounts.service` a 312,493 µs median, but that field measures from immediately before process creation until PID 1 observes exit. It includes process creation, signal delivery, and reaping delay; it is not the child command's isolated CPU time. These three samples point to where to profile next but do not prove a specific code-level cause. The regular current-source results remain in the parent [30-pair comparison report](../README.md).

The paired serial and machine-readable traces are in this directory. Their checksums are in SHA256SUMS.
