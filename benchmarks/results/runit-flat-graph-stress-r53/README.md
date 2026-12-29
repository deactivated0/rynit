# Rynit graph-load stress with runit reference measurements

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This 30-pair diagnostic boots Rynit `0.1.0-53` and runit `2.3.1-2` on the same flattened Artix root, kernel, initramfs, VirtIO devices, and VM resources. **It is not a fair competitive comparison:** Rynit loads and validates 523 unit definitions (the 11 workload units plus 512 inactive synthetic services), while runit supervises only the workload services and does not parse those Rynit definitions. The Rynit timing therefore includes additional graph-loading work. Use the [11-unit competitive comparison](../matched-runit-flat-11-r53/README.md) for the matched service-set result. The 523-unit timings below are retained to describe this stress setup, not to claim one init is faster. All 30 pairs completed with zero failed boots. Raw serial traces, attempt JSON, paired samples, image hashes, and the staged runit package signature/hash are retained.

| Metric | Rynit median | runit median | Paired Rynit − runit median | 95% median-rank interval |
| --- | ---: | ---: | ---: | ---: |
| PID 1 entry to service readiness | 32.640 ms | 21.686 ms | +10.400 ms | +9.152 to +13.050 ms |
| QEMU launch to login readiness | 2,265.754 ms | 2,259.469 ms | +7.224 ms | +2.484 to +18.526 ms |
| PID 1 read calls at readiness | 3,263 | 2,218.5 | +1,045 | +1,044 to +1,045 |
| PID 1 PSS | 3,184 KiB | 652 KiB | +2,532 KiB | +2,476 to +2,536 KiB |
| Aggregate supervisor PSS | 3,184 KiB | 2,049.5 KiB | +1,133 KiB | +1,082 to +1,137 KiB |

In this non-equivalent setup, runit reached the marker sooner. The difference includes Rynit's additional graph parse and validation, so it cannot be attributed to the supervisor alone. PID 1 PSS alone was 3,184 KiB for Rynit and 652 KiB for runit; runit's seven-process aggregate supervisor PSS was 2,049.5 KiB. These memory totals are still descriptive because the Rynit manager loaded the larger graph. P99 is omitted because 30 samples are insufficient.

| Variant | Manager-ready mean | Min–max | SD | P95 |
| --- | ---: | ---: | ---: | ---: |
| Rynit | 33.418 ms | 27.815–49.069 ms | 4.148 ms | 39.021 ms |
| runit | 21.834 ms | 16.593–30.275 ms | 3.400 ms | 29.030 ms |

See [distribution.svg](distribution.svg), paired samples, all records, image and kernel hashes, and runit staging evidence.

## Reproduction

Build and flatten the 523-unit current-source base using the steps in the [flattened graph-cache report](../graph-cache-523-r53-flat/README.md), then stage runit and reproduce this diagnostic:

```sh
RYNIT_LAB_STATE=/tmp/rynit-graph-lab python3 vm/lab.py --timeout 180 deploy \
  --refresh-fixtures --compare-guest --compare-runit --linked \
  --base /tmp/rynit-graph-lab/artix.graph-scale-523-flat.qcow2 \
  --output /tmp/rynit-graph-lab/artix.compare-runit-flat.qcow2
RYNIT_LAB_STATE=/tmp/rynit-graph-lab \
RYNIT_BENCHMARK_RUNS=/tmp/rynit-runit-flat-runs \
python3 benchmarks/compare.py --against runit --pairs 30 --timeout 90 \
  --image /tmp/rynit-graph-lab/artix.compare-runit-flat.qcow2
```

The guest used four vCPUs, 4096 MiB RAM, QEMU 11.1.3, KVM host CPU passthrough, and the Ryzen 5 3600 / CachyOS kernel 7.3.4-1-cachyos host. Host caches were uncontrolled. This is a headless console workload, not a desktop or gaming benchmark.
