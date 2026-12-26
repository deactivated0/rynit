# Diagnostic syscall trace

One separate, instrumented pair recorded PID 1 `raw_syscalls` events until service readiness. Both captures reported `RYNIT_TRACE_LOSS=0` and `RYNIT_TRACE_COMPLETE`. The trace files contain 565 Rynit and 459 Dinit syscall-entry events. This sample is diagnostic only: tracing is intrusive, the pair is too small for comparative timing, and its latency values are intentionally excluded from the 30-pair result. Use the complete raw traces to inspect the syscall sequence; do not combine these files with the timing samples.

## Per-unit timing follow-up

The comparison harness now has `--unit-timings`, which queries Rynit's unit clock after writing the readiness timestamp. It does not alter manager-to-readiness timing; it can delay the later serial login prompt. In eight untraced Rynit runs, `loopback.service` started at a median 1 ms and reached ready at a median 18 ms in seven complete timing records. The worker chain that requires loopback follows it. This identifies the `ip link set lo up` service path as the longest visible operation in this fixture, but does not isolate Rynit overhead from the command's own execution.

The associated eight-pair run had unusually slow Dinit outliers, so it is not a replacement for the 30-pair matched result. A separate ten-pair synchronous/asynchronous launch rerun found a +0.285 ms median paired `sync − async` difference (95% median-rank interval −10.974 to +6.546 ms). The interval crosses zero and the sample is small; it provides no reason to change the default launch mode. This agrees with the earlier 30-pair launch study, whose interval also crossed zero.

Raw samples and configuration: unit timing run, launch-mode run. Reproduce the former with `benchmarks/compare.py --against dinit --unit-timings --pairs 8 --image <diagnostic-Artix-image>` and the latter with `benchmarks/compare.py --launch --unit-timings --pairs 10 --image <diagnostic-Artix-image>`.
