# Three-pair Rynit unit-timing diagnostic

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../../reading-guide.md).

This separate three-pair diagnostic uses the same flattened 11-unit image and workload as the parent comparison. All six boots completed. It is for locating startup work, not for estimating the competitive timing difference.

| Rynit event | Sample 1 | Sample 2 | Sample 3 |
| --- | ---: | ---: | ---: |
| Manager initialization | 1 ms | 1 ms | 1 ms |
| Loopback ready | 6 ms | 5 ms | 5 ms |
| Mounts ready | 6 ms | 5 ms | 5 ms |
| Hostname ready | 7 ms | 3 ms | 4 ms |
| `a.service` ready | 7 ms | 6 ms | 6 ms |
| `b.service` ready | 7 ms | 6 ms | 5 ms |
| `c.service` ready | 8 ms | 7 ms | 7 ms |
| `getty.service` ready | 8 ms | 6 ms | 6 ms |
| Overall manager-to-ready | 10.023 ms | 9.145 ms | 8.747 ms |

Rynit started the workload units within 1–2 ms of manager initialization and reported readiness within 9–10 ms. The final `ready.service` one-shot is still `starting` in the per-unit record because the readiness marker is emitted by that service before its process exits; the marker is issued after its prerequisites are active. These timings do not isolate CPU time for individual commands. Raw JSON, serial output, diagnostics and summary are stored alongside this report.
