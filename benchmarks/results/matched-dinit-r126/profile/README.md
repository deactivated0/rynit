# One-pair syscall trace

This is an intrusive diagnostic sample, separate from the 30-pair timing study. It records loss-checked kernel raw-syscall tracepoints for one Rynit boot and one Dinit boot on the same current Artix comparison image. The benchmark validator confirmed `RYNIT_TRACE_LOSS=0` and `RYNIT_TRACE_COMPLETE` for both traces.

Between the comparison handoff and readiness record, this sample contained 587 Rynit versus 472 Dinit syscall entries. Rynit made 86 `read` calls (`NR 0`) and 67 `openat` calls (`NR 257`), compared with Dinit's 52 and 34. The cumulative `/proc/1/io` readiness counters for this particular pair were 2,312 and 2,268. These are counts from one traced boot, not repeated estimates; tracing changes execution cost, syscall paths do not identify the opened filenames here, and no particular config scan or performance cause is established. Profile file access paths before considering an optimization.

- Rynit raw trace
- Dinit raw trace
- Per-attempt records
