# Matched Rynit release LTO profiles

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This study measures portable x86-64 Rynit PID 1 builds from the same source
using the same host Rust 1.100.0 compiler and LLVM 23.1.5. It compares:

| Build | `opt-level` | LTO | Codegen units | Panic strategy |
| --- | ---: | --- | ---: | --- |
| Default release | 3 | off | 16 | unwind |
| Thin LTO | 3 | thin | 16 | unwind |
| Fat LTO | 3 | fat | 1 | unwind |

Each comparison completed 30 alternating candidate/reference pairs with no
failed boots. Both variants used the same Artix image, kernel, initramfs,
four-vCPU/4096-MiB QEMU configuration, and console workload: mount setup,
loopback, and three Unix socket workers. The host was a Ryzen 5 3600 running
CachyOS kernel 7.3.4 with QEMU 11.1.3. Host cache and background activity were
uncontrolled. The guest did not perform native poweroff in these measurements.

## Results

Differences are candidate minus reference. Negative readiness values mean the
candidate was faster. Intervals are 95% median-rank intervals; intervals that
cross zero do not show a readiness winner.

| Comparison | Median readiness difference | 95% interval | Median PSS difference | 95% interval | Stripped binary size |
| --- | ---: | ---: | ---: | ---: | ---: |
| Thin LTO vs default | −1.89 ms | −6.15 to +1.96 ms | −46.5 KiB | −64 to −37 KiB | 1,262,184 B vs 1,344,856 B |
| Fat LTO vs default | −0.27 ms | −4.65 to +1.40 ms | −144 KiB | −148 to −108 KiB | 1,152,728 B vs 1,344,856 B |
| Fat LTO vs thin LTO | −1.59 ms | −6.44 to +1.48 ms | −84 KiB | −102 to −68 KiB | 1,152,728 B vs 1,262,184 B |

Fat LTO lowered PSS in all 30 direct pairs against the default profile and all
30 pairs against thin LTO. Its readiness intervals cross zero in both
comparisons. The runs had high occasional latency outliers on both profiles;
for example, the fat candidate's maximum manager-to-ready time was 515.3 ms in
fat-versus-default, while its median was 18.4 ms. These outliers are retained
in the raw samples and are not counted as evidence of a profile-specific
latency regression.

The result supports fat LTO for lower resident memory and a smaller portable
binary. It does not prove faster startup. The workspace release profile now
uses fat LTO with one codegen unit; panic remains unwind. Zen 2-specific code
generation remains opt-in.

## Release validation

After selecting this profile, `cargo fmt --check`, `cargo test --workspace
--locked`, and `cargo build --workspace --release --locked` passed. Artix guest
packaging produced Rynit `0.1.0-43` and installed it into a disposable linked
QCOW2 overlay. The smoke boot reached `default.target` in 321 ms, shut down
without forcing services, left the root read-only and no managed mounts, and
powered off successfully. A separate Dinit recovery boot reached its serial
login and powered off successfully. These are release sanity checks, not
additional paired performance samples. Their JSON reports and serial logs are
in artix-validation; checksums cover the reports, package,
and tested executables.

## Raw artifacts

Each comparison directory contains `configuration.json`, all 30 paired JSON
records and serial logs, `samples.json`, `summary.json`, and `pairs.svg`:

- Thin LTO vs default
- Fat LTO vs default
- Fat LTO vs thin LTO

The exact stripped executables are in `binaries/`. The initial fat/default run
using the installed Artix Rust 1.100.1 binary was excluded because its compiler
patch version differed from the host-built fat candidate. All reported runs
use same-version host-built reference and candidate binaries. Its raw run
remains under `benchmarks/runs/compare-20261211T192246Z-371147169/` for audit.

## Reproduction

Build each PID 1 variant from the same checkout with Rust 1.100.0:

```sh
CARGO_PROFILE_RELEASE_OPT_LEVEL=3 CARGO_PROFILE_RELEASE_LTO=off \
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 cargo build -p rynit --release --locked --bin rynit
CARGO_PROFILE_RELEASE_OPT_LEVEL=3 CARGO_PROFILE_RELEASE_LTO=thin \
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 cargo build -p rynit --release --locked --bin rynit
CARGO_PROFILE_RELEASE_OPT_LEVEL=3 CARGO_PROFILE_RELEASE_LTO=fat \
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 cargo build -p rynit --release --locked --bin rynit
```

Strip each binary with `strip --strip-all`, place it at `usr/bin/rynit` in a
zstd-compressed tar archive, and pass the alternate archive to
`vm/lab.py deploy --refresh-fixtures --compare-guest --compare-candidate`. The
reference image must contain the same-toolchain default build. Run
`benchmarks/compare.py --builds --pairs 30` on each prepared image. The prepared
QCOW2 images and candidate archives are retained under
`$HOME/.cache/rynit-vm/` and `$HOME/.cache/rynit-lto-study/` on this
machine; all image hashes and full traces are included here.

These comparisons do not evaluate PGO, allocator choice, linkers, hardware
performance counters, shutdown, graphical readiness, or real Zen 2 hardware.
