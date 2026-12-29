# Portable release compiler profile

Portable release builds use Rust's optimization level 3 with fat LTO, one
codegen unit, and `panic=unwind` so the PID 1 entry point can catch a panic and
enter authenticated emergency recovery. The portable ELF is dynamically
linked against the Linux/glibc runtime; the `static` script variant is
optional and is not the packaged default. Inspection of the existing
pre-audit portable ELF found direct `DT_NEEDED` entries for `libc.so.6`, `libpthread.so.0`,
and `libdl.so.2`; that artifact predates the source changes in this audit.
This is the current source profile;
the older panic-strategy measurements below tested the former abort profile
and do not validate the current release binary. A 30-pair Artix KVM study found 48 KiB lower
median PID 1 PSS and a 5.3% smaller stripped executable, with no measured
readiness difference; see [the panic-strategy report](../benchmarks/results/compiler-panic-abort-r122/README.md). The `size` build explicitly uses `panic=unwind` to reproduce its separate measured tradeoff. The `zen2` build script option still adds
`-C target-cpu=znver2`; portable builds do not use host-specific CPU
instructions.

A current-source build-size check at commit `11b8d77`, using Rust `1.101.0`
and Zig `0.17.1`, measured stripped portable and compact PID 1 files at
1,762,816 and 1,408,432 bytes. The 20.1% size reduction is not a measured
runtime improvement: that check collected no boot, latency, RSS, or PSS data.
Keep the portable profile as default pending current-source runtime evidence.
See the [current binary-size report](../benchmarks/results/current-binary-size-r2/README.md).

## Measurement

The matched Artix KVM study built the same Rynit source with Rust 1.100.0 and
compared the default release profile, thin LTO, and fat LTO in 30 alternating
pairs for each comparison. The reference and candidate binaries shared one
portable compiler build and one guest image per pair set. The guest used four
vCPUs, 4096 MiB, the same Artix kernel and initramfs, and the same console,
mount, loopback, and three-socket workload. Host cache and background activity
were uncontrolled.

Fat LTO reduced stripped PID 1 size from 1,344,856 bytes to 1,152,728 bytes
relative to the default build, and reduced median PID 1 PSS by 144 KiB across
all 30 pairs. In a direct fat-versus-thin run it reduced median PSS by 84 KiB
(95% median-rank interval: 68 to 102 KiB lower) and stripped binary size by
109,456 bytes. The fat-versus-thin manager-to-ready median difference was
−1.59 ms, with a 95% median-rank interval from −6.44 to +1.48 ms. The interval
crosses zero, so the study does not establish a readiness-time improvement.
All three 30-pair comparisons completed without failed boots.

The measurements support fat LTO for a smaller binary and lower resident
memory. They do not establish that fat LTO makes boot faster. The raw paired
samples, per-boot JSON, image chains, plots, toolchain details, and tested
binaries are in [compiler-lto-r1](../benchmarks/results/compiler-lto-r1/README.md).

## Reproduction

The profile variants were built with:

```sh
CARGO_PROFILE_RELEASE_OPT_LEVEL=3 CARGO_PROFILE_RELEASE_LTO=off \
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 cargo build -p rynit --release --locked --bin rynit
CARGO_PROFILE_RELEASE_OPT_LEVEL=3 CARGO_PROFILE_RELEASE_LTO=thin \
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 cargo build -p rynit --release --locked --bin rynit
CARGO_PROFILE_RELEASE_OPT_LEVEL=3 CARGO_PROFILE_RELEASE_LTO=fat \
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 cargo build -p rynit --release --locked --bin rynit
```

`benchmarks/compare.py --builds --pairs 30` collected each paired study.
## Size-focused alternative

A 30-pair Artix KVM comparison evaluated `opt-level=s` against the packaged
`opt-level=3` fat-LTO release. The size build reduced stripped executable size
by 159,224 bytes (13.9%) and median PID 1 PSS by 170.5 KiB (95% interval
157–177 KiB lower). Manager-to-workload readiness did not show a difference,
but serial-login readiness was 18.853 ms slower at the paired median (95%
interval 8.410–29.951 ms). Keep level 3 as the default. `scripts/build.sh size`
selects the measured opt-level-s/unwind tradeoff explicitly. [Raw A/B data and tested
binaries](../benchmarks/results/compiler-size-s-r122/README.md)

## Compact executable alternative

A 30-pair alternating Artix KVM comparison evaluated `opt-level=z` against the
installed `opt-level=3` package. The compact candidate reduced median PID 1 PSS
by 240.5 KiB (95% median-rank interval: 230–251 KiB lower) and RSS by 236 KiB
(224–252 KiB lower); it used less PSS in all 30 pairs. The stripped candidate
was 914,240 bytes. Manager-to-ready time differed by +1.321 ms at the paired
median (interval: −21.614 to +43.853 ms), and serial-login time by +220.186 ms
(−142.559 to +472.928 ms); both intervals cross zero. There were no failed
boots. This comparison supports a smaller memory footprint, but does not show a
readiness improvement. Keep `opt-level=3` as the default and use
`scripts/build.sh compact` when binary size and PID 1 memory take priority.

Rebuilding the compact candidate with `scripts/build.sh compact --bin rynit`
produced the same stripped SHA-256 as the measured binary. Paired JSON samples,
serial logs, diagnostics, configuration, and image-chain hashes are in
[compiler-opt-z-r1](../benchmarks/results/compiler-opt-z-r1/README.md).

## rynctl command response profile

The CLI now has a separate `opt-level=z` build, leaving PID 1 and the other
tools on the portable `opt-level=3` profile. On the Ryzen 5 3600 host, a
30-pair counterbalanced test used the same current-source user manager and
measured 50 fresh CLI processes per profile in each pair for `is-active`, unit
`status`, and `list-units`. The compact CLI's paired median was 19.382 µs,
16.789 µs, and 16.439 µs lower, respectively; all three 95% bootstrap
intervals excluded zero, and the compact profile was faster in all 30 pairs
for each command. The binary fell from 434,768 to 407,352 bytes, a 6.3%
reduction. This supports the tools package's `rynctl` profile only; it is a
single native-host command measurement, not a KVM boot comparison or evidence
about PID 1 readiness. See the [run report](../benchmarks/results/rynctl-cli-profile-host-r1/README.md).

Reproduce the candidate with:

```sh
scripts/build.sh rynctl-compact
```

The Artix `PKGBUILD` builds the candidate in a separate target directory and
stages only that `rynctl` executable. Its package check compares the
default-profile and compact-profile CLI behavior; a full Artix package check
has not yet run.

## Test-derived PGO evaluation

A 30-pair Artix KVM comparison evaluated portable fat LTO against a same-source
fat-LTO binary built with LLVM PGO data from `cargo test --workspace --locked`.
The PGO readiness median was 0.717 ms slower, with a 95% paired median-rank
interval from 0.680 ms faster to 5.972 ms slower. PGO increased median PID 1
PSS by 76 KiB (interval: 32 to 102 KiB) and stripped size by 85,592 bytes.
This test-derived profile is not selected. Its training workload came from unit
and integration tests rather than an instrumented PID 1 boot, so it does not
rule out a more representative PGO study. [Raw profiles, binaries, traces and
configuration](../benchmarks/results/compiler-pgo-tests-r1/README.md)

A second study trained from the release-optimized workspace suite. Its paired
readiness median was +1.915 ms (95% interval −0.812 to +8.494 ms), and PGO
increased median PSS by 36 KiB (interval: 24 to 52 KiB) and stripped size by
68,200 bytes. A subsequent instrumented Artix boot trained on the matched
console workload and fed a 30-pair same-source comparison. Its PGO readiness
median was 0.134 ms slower (95% interval −0.125 to +0.280 ms), while median
PSS rose by 89.5 KiB (interval +67 to +110 KiB) and the binary grew by 15,704
bytes. Neither boot time nor resource use supports selecting PGO. The boot
profile, training serial logs, and paired raw traces are retained in the
[boot-trained PGO report](../benchmarks/results/compiler-pgo-boot-r1/README.md).
The release-test profile and traces are in
[compiler-pgo-release-tests-r1](../benchmarks/results/compiler-pgo-release-tests-r1/README.md).

The static-linkage pilot's sequential result was followed by a 30-pair
alternating Artix KVM study. Static readiness was 731.5 ms slower at the paired
median (95% median-rank interval 695–893 ms), and static was slower in all 30
pairs. Manager initialization was 96 ms slower at the paired median (interval
58–163 ms). Both groups had zero failed boots. The static executable was
82.5% larger stripped (2,090,400 versus 1,145,304 bytes); one separate smoke
sample showed PSS 123 KiB higher. The tested result does not support a static
default, so the portable release remains dynamically linked. [Paired raw data
and limitations](../benchmarks/results/compiler-link-static-r2/README.md) ·
[Sequential pilot](../benchmarks/results/compiler-link-static-r1/README.md)

## Zen 2 host-passthrough build

A 30-pair Artix KVM comparison ran the portable package against a same-source
`-C target-cpu=znver2` candidate compiled inside the Artix guest with Rust
1.100.1 / LLVM 23.1.7. The host was a Ryzen 5 3600 with QEMU 11.1.3, KVM,
host CPU passthrough, four guest CPUs, and 4 GiB RAM. All 60 boots reached the
matched console readiness and login markers; all 60 poweroffs were orderly,
with root read-only and zero failed attempts.

The Zen 2 candidate's manager-to-workload readiness median was 95.834 ms
lower, but its 95% paired median-rank interval (−208.923 to +44.363 ms)
crossed zero. Login readiness and poweroff intervals also crossed zero. PID 1
PSS was 22.5 KiB lower at the paired median (95% interval 17–84 KiB lower).
This does not establish a readiness or shutdown winner; keep the portable
profile as the default. It validates the Zen 2-targeted binary inside a
host-passthrough VM, not a native physical boot or gaming performance. The
deployment record, exact binary hashes, all paired traces, plot, configuration,
and checksums are in the 30-pair report.

## Secure MiMalloc allocator study

A 30-pair Artix KVM A/B compared the portable Rust `System` allocator against
the optional `allocator-mimalloc` secure mode in the same source build. All 60
boots reached console readiness and completed orderly poweroff. Manager-to-
workload readiness was inconclusive: MiMalloc's paired median was 11.894 ms
slower, with a 95% interval from 24.418 ms faster to 73.921 ms slower. Login
readiness was also inconclusive. MiMalloc used 4,644 KiB more PID 1 PSS at the
paired median (95% interval 4,634–4,701 KiB more), and its poweroff was 34.560
ms slower at the paired median (95% interval 28.713–35.998 ms slower). Keep
Rust's system allocator as the default. The study measures Rust allocations;
linked C libraries continue to use their own allocator interfaces. The guest
used Rust 1.100.1 and GCC 16.2.1. Report, paired traces, build hashes, and
checksums.

Hardware performance counters now cover the competitive console matrix.
Representative desktop boot-profile and native physical Zen 2 boot validation
remain future measurements.

## Unwind-table flag check

The current release build was rebuilt with `-C force-unwind-tables=no` as a
targeted memory-footprint probe. The Rynit ELF was byte-identical to the
normal release (SHA-256
`34bd36a59f0763bcf0f2672d288d08c161fd1c151f4acd32bbece16cf93a35b1`), and
both retained the same glibc and `libgcc_s` dependencies. The flag therefore
does not remove the measured runtime mappings and is not part of the release
profile. The two current-source Artix memory-profile samples measured 3,444
KiB RSS and 2,151 KiB PSS each; the executable, glibc, and `libgcc_s`
accounted for 2,640 KiB RSS and 1,563 KiB PSS combined. [Profile and raw
samples](../benchmarks/results/artix-current-source-r1/README.md)
