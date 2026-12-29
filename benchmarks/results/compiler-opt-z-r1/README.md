# Compact Rust optimization comparison (`opt-level=z`), Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This is a 30-pair alternating boot comparison between a compact `opt-level=z`
Rynit binary and the `opt-level=3` Rynit already installed in the reference
image. It does not compare competing init systems. The guest had 4 vCPUs and
4096 MiB, with the same Artix kernel, initramfs, console, mount, loopback, and
three Unix-socket worker workload. Host: AMD Ryzen 5 3600, CachyOS kernel
7.3.4-1, QEMU 11.1.3. Host cache and background load were uncontrolled. All 30
pairs completed; neither side had failed boots.

## Results

Differences are candidate minus reference. Intervals are 95% median-rank
intervals from the paired samples.

| Metric | `opt-level=z` median | `opt-level=3` median | Paired median difference (95% interval) |
| --- | ---: | ---: | ---: |
| Manager to workload ready | 992.406 ms | 995.684 ms | +1.321 ms (−21.614 to +43.853 ms) |
| Serial login ready | 10,027.871 ms | 9,818.357 ms | +220.186 ms (−142.559 to +472.928 ms) |
| PID 1 RSS | 2,890 KiB | 3,116 KiB | −236 KiB (−252 to −224 KiB) |
| PID 1 PSS | 1,357 KiB | 1,585.5 KiB | −240.5 KiB (−251 to −230 KiB) |

PSS and RSS were lower for the candidate in every pair. Both readiness
intervals cross zero, so this run does not demonstrate that either build is
faster. The result supports a lower-memory compact profile; it does not justify
changing the portable default. The candidate executable was 914,240 bytes after
stripping. The baseline is the executable installed in the exact reference
image whose QCOW2 chain and hashes are recorded in `raw/configuration.json`.

## Reproduction

The tested candidate was built from the working tree with Rust 1.100.0:

```sh
CARGO_TARGET_DIR=/tmp/rynit-opt-z CARGO_PROFILE_RELEASE_OPT_LEVEL=z \
  cargo build --locked --release -p rynit --bin rynit
cp /tmp/rynit-opt-z/release/rynit /tmp/rynit-opt-z-rynit
strip --strip-all /tmp/rynit-opt-z-rynit
```

The project build script now reproduces it:

```sh
CARGO_TARGET_DIR=/tmp/rynit-compact-rebuild \
  scripts/build.sh compact --bin rynit
cp /tmp/rynit-compact-rebuild/release/rynit /tmp/rynit-compact-rebuilt
strip --strip-all /tmp/rynit-compact-rebuilt
sha256sum /tmp/rynit-compact-rebuilt /tmp/rynit-opt-z-rynit
```

Both outputs were 914,240 bytes with SHA-256
`63d022c1df6503442e2eb13f455848e9b4d21e5bda37b6b0c50b7f83b113d8a4`.
The stripped test binary and candidate package are retained here. The raw
folder contains all paired samples, per-boot JSON, serial logs, diagnostics,
comparison summary, VM configuration, and image-chain hashes. The source-tree
hash records the Rust files present when this record was prepared. The
`opt-level=3` package copied from the later all-packages build is retained for
context only; it is not used as a substitute for the reference executable in
the measured image.

The release test command `cargo test --locked --release -p rynit` passed on
retry: 141 tests passed across the library, binary, and integration targets.
The initial parallel run had two transient `flock`-related `WouldBlock`
failures in log-store tests; those two tests passed individually, and the full
package suite passed on the subsequent run. This transient test behavior
remains noted rather than hidden. Later parallel release reruns passed 20/20
focused log-store test runs and 30/30 complete core-library test runs, but did
not identify the cause or prove a race impossible. See the
[flock rerun report](../logstore-flock-recheck-r1/README.md). The successful
full-package retry output is retained as `release-tests.log`.
