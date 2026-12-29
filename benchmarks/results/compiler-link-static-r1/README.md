# Static versus dynamic PID 1 linkage (Artix KVM, r1)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This study evaluates the workspace's dynamic glibc release against a static glibc PIE built from the same source with `-C target-feature=+crt-static`. Rust was 1.100.0 on x86_64. The static executable was manually installed as `/usr/bin/rynit` in a disposable linked Artix QCOW2 overlay; all other binaries, units, kernel, initramfs, and guest configuration came from the same base image. Both images used four KVM vCPUs, 4 GiB RAM, the Ryzen 5 3600 host with CPU passthrough, Artix kernel `7.3.8-artix1-1`, and the same direct `default.target` plus serial-login readiness harness.

## Thirty-run results

The dynamic image ran all 30 boots first, followed by all 30 static boots. All attempts completed. Host cache and background load were uncontrolled; this sequential ordering is not a randomized paired design, so the observed readiness difference cannot be fully attributed to linkage.

| Metric | Variant | Median | Mean | Min | Max | Std. dev. | P95 |
|---|---|---:|---:|---:|---:|---:|---:|
| Manager initialization | Dynamic | 642.5 ms | 649.3 ms | 561 ms | 863 ms | 58.0 ms | 748 ms |
| Manager initialization | Static PIE | 811.5 ms | 819.5 ms | 695 ms | 1,025 ms | 89.9 ms | 973 ms |
| Target readiness | Dynamic | 1,790.5 ms | 1,801.6 ms | 1,706 ms | 1,993 ms | 75.3 ms | 1,972 ms |
| Target readiness | Static PIE | 2,467 ms | 2,466.1 ms | 2,249 ms | 2,903 ms | 151.9 ms | 2,675 ms |

The individual samples and serial traces are retained in the dynamic run and the static run. Both runs completed 30/30 boots with the same readiness target; each run directory includes `SHA256SUMS`. P99 is omitted because 30 observations do not support a useful P99 estimate.

The stripped dynamic executable is 1,145,304 bytes; the stripped static PIE is 2,090,400 bytes, **945,096 bytes (82.5%) larger**. The build outputs and hashes are retained here. The static version passed the full Artix smoke suite with orderly shutdown and the Dinit recovery boot. The smoke test's single PID 1 memory observations were dynamic 4,152 KiB RSS / 2,747 KiB PSS and static 2,876 KiB RSS / 2,870 KiB PSS. These separate single-run readings do not establish a memory improvement; static PSS was 123 KiB higher.

## Decision and limitations

The measured data does not justify changing the portable release to static linkage: the static binary is substantially larger and the static run showed higher manager initialization and target readiness in this sequential sample. The lack of randomized pairing and isolated memory samples mean this is a candidate rejection signal, not a causal performance claim. Keep the dynamic release profile. A randomized paired linkage study and physical Zen 2 validation remain open.

## Reproduction

Build the variants as documented in `build.txt`, inject the static PID 1 into a linked disposable Artix overlay, then run `benchmarks/boot.py --runs 30 --image IMAGE` for each image with the same kernel and initramfs. `dynamic-configuration.json` and `static-configuration.json` record full disk-chain hashes, host, QEMU, kernel, and guest resources. `input-hashes.txt` records the built binaries and final overlays; `source-hashes.txt` covers Rust source, manifests, and the VM benchmark harness. The intermediate failed install attempt is retained as `static-install-attempt.serial`; it occurred after copying the binary and before any benchmark run.
