# Size-focused Rust optimization, Artix KVM, r122

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This 30-pair A/B study compares the packaged portable Rynit build (`opt-level=3`, fat LTO, one codegen unit) with a same-source candidate built using `opt-level=s`, fat LTO, and one codegen unit. The paired runs alternate which build boots first. Both use the same Artix image, Linux kernel, initramfs, four-vCPU/4-GiB VM, and workload (mounts, loopback, and three Unix socket workers). The host was a Ryzen 5 3600 running CachyOS kernel 7.3.4 with QEMU 11.1.3; host cache and background load were uncontrolled. All 30 pairs completed without failed boots.

## Results

Candidate minus reference; intervals are 95% median-rank intervals.

| Metric | `opt-level=s` median | `opt-level=3` median | Paired median difference (95% interval) |
| --- | ---: | ---: | ---: |
| Manager to workload ready | 25.777 ms | 24.861 ms | +0.808 ms (−0.542 to +2.958 ms) |
| Serial login ready | 2,261.033 ms | 2,246.280 ms | +18.853 ms (+8.410 to +29.951 ms) |
| PID 1 RSS | 2,936 KiB | 3,094 KiB | −168 KiB (−176 to −152 KiB) |
| PID 1 PSS | 1,403 KiB | 1,561 KiB | −170.5 KiB (−177 to −157 KiB) |

The stripped candidate binary is 984,472 bytes; the packaged reference is 1,143,696 bytes, a 13.9% reduction. Candidate manager-to-ready timing did not establish a difference. The serial-login interval favored the default build, while candidate PID 1 memory was lower in every pair. The candidate also had a 74.688 ms manager-readiness outlier, retained in the raw data.

## Decision

Keep `opt-level=3` as the default because it has the better measured login readiness and no proven manager-readiness disadvantage. Add `scripts/build.sh size` as an explicit size-oriented build for deployments that prefer lower PID 1 memory and binary size. This is a tradeoff, not a general performance win. The test only measures a console VM workload; it does not establish full desktop readiness, gaming performance, native Ryzen behavior, or physical RX 590 performance.

## Reproduction and artifacts

The exact candidate binary, candidate package, packaged reference executable, image hashes, configuration, 30 paired JSON records, serial logs, diagnostics, samples and summary are retained here. The comparison used:

```sh
scripts/build.sh size
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 vm/lab.py deploy \
  --refresh-fixtures --compare-guest \
  --compare-candidate rynit-opt-level-s.pkg.tar.zst --linked \
  --base artix.gaming-current-r121.qcow2 --output artix.opt-s-current-r122.qcow2
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 benchmarks/compare.py \
  --image artix.opt-s-current-r122.qcow2 --builds --pairs 30 --timeout 90
```

The QCOW2 overlay and base image remain in `$HOME/.cache/rynit-vm/`; the base image SHA256 is recorded in `configuration.json`. Checksums cover the report metadata, binaries, and raw samples.
