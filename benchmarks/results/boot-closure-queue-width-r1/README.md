# Boot dependency-queue width microbenchmark

**Decision: keep the production `usize` queue.** A `u16` queue requests 24 KiB less memory at the 4,096-unit graph limit, but repeated paired runs made large dependency closures slower. The small-graph timing did not show a reliable gain. The runtime change was reverted.

This measures only the dependency-closure function on one host. It is not a full boot, service-readiness, shutdown, competitor, VM, or gaming benchmark. No GPU or passthrough test was run.

For plain-language definitions of timing and uncertainty terms, see the [benchmark reading guide](../../reading-guide.md).

## Setup

- Host: AMD Ryzen 5 3600, Linux `7.4.0-lfs-x86_64`
- Rust: `1.101.0`; linker: Zig `0.17.1`
- Three separate process runs, each with 31 alternating pairs per graph
- Each paired sample averaged 512 dependency-closure calls per queue type
- The reported difference is **u16 queue minus usize queue** in nanoseconds per call. Positive means the compact queue took longer.
- The 95% interval is a bootstrap interval from 10,000 resamples of the 31 paired samples. `u16 faster` counts pairs where the compact queue took less time.
- The small graph has 64 units and a two-unit boot closure. The chain and wide graphs each have 4,096 units and a closure that includes the full graph.

## Results

Times are nanoseconds per call (`ns/call`). “Original queue” is the current `usize` implementation; “compact queue” is the tested `u16` candidate. A positive extra-time value means the compact queue took longer. The last column counts only pairs where the compact queue was strictly faster.

| Test graph | Run | Original queue (`usize`, ns/call) | Compact queue (`u16`, ns/call) | Extra time with compact queue (median; 95% range, ns/call) | Pairs where compact queue was faster (out of 31) |
|---|---:|---:|---:|---:|---:|
| 64-unit small | 1 | 36 | 36 | 0 (0 to +1) | 4 / 31 |
| 64-unit small | 2 | 40 | 40 | +1 (+1 to +2) | 7 / 31 |
| 64-unit small | 3 | 35 | 37 | +2 (+2 to +2) | 2 / 31 |
| 4,096-unit chain | 1 | 22,344 | 23,781 | +1,666 (+1,181 to +1,761) | 5 / 31 |
| 4,096-unit chain | 2 | 23,663 | 25,699 | +1,864 (+1,746 to +2,434) | 1 / 31 |
| 4,096-unit chain | 3 | 21,745 | 23,379 | +1,625 (+1,566 to +1,676) | 0 / 31 |
| 4,096-unit wide | 1 | 23,116 | 25,050 | +2,122 (+1,454 to +2,827) | 2 / 31 |
| 4,096-unit wide | 2 | 22,617 | 24,293 | +1,616 (+1,568 to +1,763) | 0 / 31 |
| 4,096-unit wide | 3 | 20,901 | 22,500 | +1,669 (+1,556 to +1,805) | 0 / 31 |

At 4,096 units, the queue's requested storage falls from 32,768 bytes (`usize`) to 8,192 bytes (`u16`), a 24,576-byte or 75% reduction. The measured candidate was slower in every large-graph run, and all six large-graph paired intervals were above zero. The measured small-graph differences were only 0–2 ns per call and did not favor `u16` consistently. The memory reduction therefore did not justify the large-graph latency cost.

## Reproduction

The checked-in example keeps the pre-change traversal and the rejected compact candidate side by side. It checks that both return the same closure and also checks the production function's result. Run it with the project's Games2-local Zig linker wrapper:

```sh
CARGO_TARGET_DIR=/mnt/Games2/rynit/vm/state/target \
TMPDIR=/mnt/Games2/rynit/vm/state/tmp \
CC=/mnt/Games2/rynit/vm/state/zig-cc-clippy.sh \
RUSTFLAGS='-C linker=/mnt/Games2/rynit/vm/state/zig-cc-clippy.sh' \
cargo run --release --locked --offline -p rynit --example boot_closure_microbench
```

The three final console outputs are retained on Games2 at `/mnt/Games2/rynit/vm/state/boot-closure-u16-r4-20261229.txt`. These timings describe this host and function only.
