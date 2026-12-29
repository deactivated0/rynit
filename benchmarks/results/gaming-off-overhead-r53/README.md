# Gaming disabled-mode launch overhead (Artix KVM, r53)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This paired microbenchmark measures the disabled `rynctl gaming run` launch path in Artix KVM. It does not measure in-game performance.

## Method

- The guest ran the `gaming-lab.target` on the Artix `rynit-gaming 0.1.0-6` image `artix.gaming-guardian-nested-r52.qcow2`.
- Each run warmed both launch paths ten times, then measured 120 paired launches of `/usr/bin/true`: direct execution versus `rynctl gaming run -- /usr/bin/true` while gaming was disabled.
- Pair order alternated to reduce order bias. The measured value is wrapper elapsed time minus direct elapsed time from Python `perf_counter_ns()` around `subprocess.run()`.
- Three complete guest test runs were performed on the same VM image. The suite also required no remaining `rynit-gaming` process or launch cgroup after disabled-mode execution.

## Results

| Run | Pairs | Median extra | Mean extra | P95 extra |
|---:|---:|---:|---:|---:|
| 1 | 120 | 0.657 ms | 0.673 ms | 0.832 ms |
| 2 | 120 | 0.641 ms | 0.660 ms | 0.822 ms |
| 3 | 120 | 0.657 ms | 0.674 ms | 0.793 ms |

Across these runs, the observed median overhead ranged from 0.641 to 0.657 ms and P95 from 0.793 to 0.832 ms. This is one VirtIO/QEMU guest configuration and a trivial command; it does not represent Steam startup or game frame-time impact. The disabled path starts no guardian and leaves no persistent launcher process.

## Raw evidence

- `pair-run-01.*`, `pair-run-02.*`, and `pair-run-03.*` contain the serial logs and machine-readable VM summaries. Each serial trace includes the measured pair statistics and successful gaming suite completion.
- The tested VM and package artifacts are retained in `vm/state/artix.gaming-guardian-nested-r52.qcow2` and `vm/state/packages/artix.gaming-guardian-nested-r52/`.
