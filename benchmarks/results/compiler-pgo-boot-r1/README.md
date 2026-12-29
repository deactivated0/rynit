# Boot-trained LLVM PGO evaluation

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

An instrumented current-source Rynit boot trained LLVM PGO on the matched
Artix console workload. The guest wrote a 346,888-byte raw profile to a
dedicated VirtIO ext4 disk, PID 1 completed its orderly poweroff, and
`llvm-profdata` merged the counters for 1,870 functions. The training image
SHA-256 is recorded in `boot.profdata.json`; the raw and merged profiles plus
console and diagnostic serial streams are retained here.

The PGO-use binary was compared against a portable binary built from the same
source tree. Both ran on the same Artix image, kernel, initramfs, workload,
CPU allocation, and memory allocation. The comparison alternated order for 30
pairs and had zero failed boots.

| Metric | PGO | Portable | Paired PGO minus portable |
| --- | ---: | ---: | ---: |
| Manager to workload ready, median | 6.893 ms | 6.767 ms | +0.134 ms (95% median-rank interval −0.125 to +0.280 ms) |
| PID 1 PSS, median | 1,685.5 KiB | 1,576.5 KiB | +89.5 KiB (interval +67 to +110 KiB) |
| Binary size | 1,338,536 bytes | 1,322,832 bytes | +15,704 bytes |

The readiness interval crosses zero, so this study does not establish a boot
time improvement. PGO increased PSS and binary size, so the PGO build is not
selected for the release profile. This is one matched console workload on a
VM; it is not a desktop, shutdown, or physical gaming result.

The 30-pair configuration, summary, per-run JSON, diagnostics, and serial
logs are in `pairs/`. The exact portable and PGO-use executables
are retained in `inputs/`; SHA-256 checksums cover all report
artifacts.

The training path is reproducible with `benchmarks/pgo_boot.py`; it requires
an existing Artix lab image, LLVM `llvm-profdata`, `debugfs`, `mke2fs`, QEMU,
and sufficient temporary storage. Example:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-state \
RYNIT_PGO_TARGET=/tmp/rynit-pgo-generate \
CARGO_TARGET_DIR=/path/to/rynit/target \
python3 benchmarks/pgo_boot.py \
  --image /tmp/rynit-lab-state/artix-current-desktop-v57.qcow2 \
  --raw-dir /tmp/rynit-pgo-raw \
  --profile benchmarks/results/compiler-pgo-boot-r1/boot.profdata
```

Rebuild both executables, install the portable build as the matched reference
inside a disposable comparison image, and run the alternating pairs with
`benchmarks/pgo_compare.py`:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-state \
python3 benchmarks/pgo_compare.py \
  --image /tmp/rynit-lab-state/artix-current-desktop-v57.qcow2 \
  --profile benchmarks/results/compiler-pgo-boot-r1/boot.profdata \
  --output /tmp/rynit-pgo-comparison-rerun \
  --pairs 30
```

The paired comparison used QEMU 11.1.3 on an AMD Ryzen 5 3600 host running
kernel `7.3.4-1-cachyos`, with four guest vCPUs and 4096 MiB. Host cache state
was uncontrolled. The comparison image was based on the retained Artix desktop
image; the installed reference was replaced inside the disposable overlay by
the same-source portable build. PGO and portable ELF SHA-256 values were
`46b0d6a1fd3dd8ced3e599cc51b34e0eb347140cf93a401c71654407c9cacbd2` and
`c14068108afcaee05313880e152315ce10dafce62e3f0ea2f18b194c5408a67f`,
respectively.
