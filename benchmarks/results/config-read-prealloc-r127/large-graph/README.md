# 523-unit configuration read comparison

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../../reading-guide.md).

This is the large-graph half of the read-preallocation A/B study. The fixture contains 523 units and 524 ordering edges. `candidate` is the previous binary; `reference` is the updated binary. The 30 alternating pairs completed without failed attempts.

| Metric | Previous median | Updated median | Paired previous minus updated |
|---|---:|---:|---:|
| PID 1 read calls | 4,855 | 3,291 | +1,565; 95% interval [+1,564, +1,565] |
| Manager-to-ready | 38.560 ms | 39.411 ms | -0.328 ms; 95% interval [-1.997, +2.208] |
| PID 1 PSS | 3,152 KiB | 3,170 KiB | -18 KiB; interval crosses zero |

The syscall reduction is repeatable, but the readiness data does not establish a timing winner. The high maximum readiness times show host scheduling noise; use the paired median and interval rather than the mean. Raw attempt records, serial logs, the deployment log, a distribution plot and checksums are included here.
