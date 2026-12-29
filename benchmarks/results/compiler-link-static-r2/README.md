# Paired static versus dynamic PID 1 linkage (Artix KVM, r2)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This alternating-order paired study compared the workspace's portable dynamic glibc Rynit binary with a static glibc PIE built from identical Rust source using `-C target-feature=+crt-static`. The static PID 1 was installed at `/usr/bin/rynit` in a linked QCOW2 overlay whose parent is the dynamic image. The harness verified identical kernel/initramfs hashes and the exact common QCOW2 backing chain before starting. All other guest executables, units, and configuration were identical.

The new `scripts/build.sh static` release option successfully built every binary target in the default Rynit package. Its Rynit binary hash matches the static binary used in this VM study; the default `portable` build remains dynamically linked.

The guest used Artix Linux x86_64, four KVM vCPUs, 4 GiB RAM, VirtIO storage/network, and direct boot to `default.target` plus a serial login prompt. The host was a Ryzen 5 3600 running CachyOS kernel `7.3.4-1-cachyos`; QEMU was 11.1.3. Host cache and background activity were uncontrolled; no host cache eviction was performed.

## Results

All 30 pairs completed without failures. The order alternated dynamic-first and static-first. Lower time is better.

The median-rank intervals assume independent pair differences. Alternating order reduces systematic drift, but uncontrolled host load and time correlation can still affect the interval.

| Metric | Dynamic median | Static median | Static − dynamic paired median (95% median-rank interval) |
|---|---:|---:|---:|
| Manager initialization | 717.5 ms | 821 ms | +96 ms (58 to 163 ms) |
| `default.target` readiness | 1,850 ms | 2,609 ms | **+731.5 ms (695 to 893 ms)** |
| Serial login readiness | 9,287.6 ms | 10,144.9 ms | +654.2 ms (143 to 1,099 ms) |

Static readiness was slower in all 30 pairs. Dynamic target readiness ranged from 1,707 to 1,960 ms (P95 1,949 ms); static ranged from 2,342 to 3,065 ms (P95 2,857 ms). The paired results support keeping the portable dynamic release profile on this host, kernel, and workload. They do not establish that all static linking is slower on every platform.

The static executable also measured 2,090,400 bytes stripped versus 1,145,304 bytes dynamic (82.5% larger). Separate one-run smoke measurements showed static PSS 123 KiB higher; those readings are not part of this paired readiness study. The complete sequential pilot is retained in [r1](../compiler-link-static-r1/README.md).

## Raw data and reproducibility

- `configuration.json`: resources, QEMU, host, kernel/initramfs hashes, and both complete image-chain hashes.
- `samples.json`, `summary.json`, and all 60 `*.serial` / `*.json` attempt files: every paired result.
- `SHA256SUMS`: checksums for retained artifacts.
- `input-hashes.txt`: benchmark harness, Rust source and manifest, and tested binary hashes.

Reproduce with the same linked image pair:

```sh
RYNIT_BENCHMARK_RUNS=/path/to/results \
  python3 benchmarks/linkage.py \
  --dynamic-image /path/to/dynamic.qcow2 \
  --static-image /path/to/static-overlay.qcow2 \
  --pairs 30 --cpus 4 --memory 4096
```

The linked images and their backing chain are large temporary artifacts and were not copied into this result directory. `configuration.json` records each image and hash; the binaries and source hashes are retained in the r1 compiler study. This is a VM CPU/storage result, not a physical gaming or GPU benchmark.
