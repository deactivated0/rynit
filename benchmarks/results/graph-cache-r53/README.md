# Current Artix graph-cache comparison, Rynit 0.1.0-53

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Thirty alternating paired boots compared the compiled service graph with text configuration loading on one Artix image. Both variants used the same 4-vCPU, 4-GiB VM, kernel, initramfs, 11-unit comparison graph and console readiness workload. All 30 pairs completed; neither variant had a failed attempt. Raw serial traces, diagnostics, attempt JSON, paired samples, full summary, image-chain hashes, and the package archives are retained in this directory.

| Metric | Compiled median | Text median | Paired compiled − text median | 95% median-rank interval |
| --- | ---: | ---: | ---: | ---: |
| PID 1 entry to service readiness | 513.459 ms | 488.243 ms | +19.062 ms | +0.103 to +37.354 ms |
| QEMU launch to login readiness | 7,633.233 ms | 7,740.616 ms | +25.542 ms | −356.755 to +318.912 ms |
| PID 1 read calls at readiness | 5,549 | 5,557.5 | −9 | −9 to −9 |
| PID 1 PSS | 1,592 KiB | 1,596 KiB | −7 KiB | −8 to +4 KiB |

The compiled path removed nine PID 1 read calls in every pair, but manager-to-ready time was 19.062 ms slower at the paired median; the interval excludes zero by a small margin. Login readiness and PSS show no established difference. Keep text loading as the default for this workload. This result does not establish a general performance effect: the host page cache was uncontrolled, the VM used a linked image chain, and the measured graph contains 11 units. P99 is omitted because 30 observations are insufficient under the benchmark policy.

The per-variant manager-to-ready statistics are:

| Variant | Mean | Min–max | SD | P95 |
| --- | ---: | ---: | ---: | ---: |
| Compiled | 510.725 ms | 426.012–634.331 ms | 38.368 ms | 579.701 ms |
| Text | 497.743 ms | 452.077–568.455 ms | 29.730 ms | 546.599 ms |

The paired plot is [distribution.svg](distribution.svg). Full quantiles and every pair are in raw/summary.json and raw/samples.json.

## Reproduction

This run built and installed the current core packages inside the disposable Artix guest from the checked-out source. The PKGBUILD check passed 141 tests. The exact base image chain is identified by SHA-256 in `raw/configuration.json`; the base files are `vm/state/artix.fstab-package-artix-r111.qcow2` and its recorded backing images. Keep the output and scratch artifacts on a filesystem with enough free space; this overlay is about 424 MiB.

```sh
mkdir -p /tmp/rynit-graph-lab
mkdir -p /tmp/rynit-graph-lab/installed/artix.fstab-package-artix-r111.qcow2
cp vm/state/installed/artix.fstab-package-artix-r111.qcow2/{vmlinuz,initramfs} \
  /tmp/rynit-graph-lab/installed/artix.fstab-package-artix-r111.qcow2/
RYNIT_LAB_STATE=/tmp/rynit-graph-lab python3 vm/lab.py --timeout 180 deploy \
  --build-in-guest --compare-guest --compare-graph --linked \
  --base vm/state/artix.fstab-package-artix-r111.qcow2 \
  --output /tmp/rynit-graph-lab/artix.graph-current.qcow2
RYNIT_LAB_STATE=/tmp/rynit-graph-lab \
RYNIT_BENCHMARK_RUNS=/tmp/rynit-graph-runs \
python3 benchmarks/compare.py --graph-cache --pairs 30 --timeout 90 \
  --image /tmp/rynit-graph-lab/artix.graph-current.qcow2
```

QEMU used KVM and host CPU passthrough on the Ryzen 5 3600 host, with QEMU 11.1.3 and CachyOS kernel 7.3.4-1-cachyos. The benchmark never modifies the host init or bootloader. The workload is a console VM test and says nothing about physical GPU or gaming performance.
