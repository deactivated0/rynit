# Release panic strategy, Artix KVM, r122

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This 30-pair A/B study compares the packaged portable release (`panic=unwind`) with a same-source build using `panic=abort`; both use opt-level 3, fat LTO, and one codegen unit. The pairs alternate which build boots first. Both use the same Artix image, kernel, initramfs, four-vCPU/4-GiB guest, and workload (mounts, loopback, and three Unix socket workers). The host was a Ryzen 5 3600 running CachyOS kernel 7.3.4 with QEMU 11.1.3; host cache and load were uncontrolled. All pairs completed without failed boots.

## Results

Candidate minus reference; intervals are 95% median-rank intervals.

| Metric | `panic=abort` median | `panic=unwind` median | Paired median difference (95% interval) |
| --- | ---: | ---: | ---: |
| Manager to workload ready | 26.504 ms | 26.494 ms | −0.117 ms (−1.277 to +1.369 ms) |
| Serial login ready | 2,278.511 ms | 2,278.971 ms | +2.627 ms (−2.913 to +20.411 ms) |
| PID 1 RSS | 3,044 KiB | 3,094 KiB | −48 KiB (−52 to −8 KiB) |
| PID 1 PSS | 1,511 KiB | 1,561 KiB | −48 KiB (−52 to −8 KiB) |

The stripped executable decreased from 1,143,696 bytes to 1,083,504 bytes (5.3%). Both readiness intervals include zero. The abort build used less PID 1 RSS and PSS in all 30 pairs. This supports the smaller release profile for this workload; it does not prove faster boot or establish behavior under every failure mode.

## Decision and safety scope

Release builds now use `panic=abort`; test builds retain unwinding. Rynit PID 1 is single-threaded and does not catch panics, so an uncaught panic already exits the process and cannot preserve service supervision. Aborting skips Rust destructors during that fatal path; kernel descriptor cleanup still occurs when the process exits. This change must not be described as panic recovery. Runtime errors continue to use explicit `Result` paths and emergency recovery behavior.

The `size` build explicitly sets `panic=unwind` to reproduce the separate `opt-level=s` study and preserve its measured binary. The production default remains opt-level 3. This report covers a console VM workload only, not native Ryzen performance or physical Radeon gaming.

## Reproduction and artifacts

The exact candidate/reference binaries, candidate archive, VM image hashes, build profile, paired JSON records, serial logs, diagnostics, samples and summary are retained here. The Artix `makepkg` rebuild ran in the guest and passed the workspace checks (64 library, 30 manager integration, 19 gaming, 6 migration and remaining CLI/helper tests). The resulting packaged PID 1 executable was 1,074,064 bytes; its hash differs from the host-built paired-test binary because the guest package build uses its configured compiler/linker environment. The packaged image then passed the Rynit smoke boot and Dinit recovery boot. Rynit shutdown was orderly with root read-only and zero managed mounts; Dinit reached its serial login. The packaged build also passed the headless Artix desktop-gaming lifecycle, including authenticated session startup and clean teardown; this validates integration, not FPS or Radeon performance. Those package and boot logs are under `packaging/`. The A/B candidate was built with:

```sh
CARGO_PROFILE_RELEASE_PANIC=abort CARGO_PROFILE_RELEASE_OPT_LEVEL=3 \
  CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 \
  cargo build --release --locked -p rynit --bin rynit
```

The retained QCOW2 overlay and base image are in `$HOME/.cache/rynit-vm/`; hashes are in `configuration.json`.
