# Current Artix graph-cache scale comparison, Rynit 0.1.0-53

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This 30-pair experiment compares text loading with the validated compiled cache for a 523-unit graph: the 11-unit matched console workload plus 512 inactive synthetic services. The current Rynit packages were built and installed inside the Artix guest; the package check passed 141 tests. A second disposable deployment added the scale fixture, and its serial log verifies `Validated 523 units`, compiled 523 units into the cache, and recorded a 189,300-byte cache. Every boot verified that the requested graph source was used. All 30 pairs completed with zero failures.

| Metric | Compiled median | Text median | Paired compiled − text median | 95% median-rank interval |
| --- | ---: | ---: | ---: | ---: |
| PID 1 entry to service readiness | 472.037 ms | 480.384 ms | −15.485 ms | −39.992 to +1.048 ms |
| QEMU launch to login readiness | 5,141.323 ms | 5,102.785 ms | −48.402 ms | −252.173 to +208.427 ms |
| PID 1 read calls at readiness | 2,254 | 3,281 | −1,027 | −1,027 to −1,027 |
| PID 1 PSS | 3,248 KiB | 3,184 KiB | +67.5 KiB | +64 to +68 KiB |

Compiled loading consistently removes 1,027 PID 1 read calls and has a 15.485 ms faster paired readiness median, but the confidence interval includes zero. It also uses more PID 1 PSS in this run. The evidence does not establish a repeatable readiness improvement, so text loading remains the default. Two unusually low readiness observations (43.948 ms for text and 146.998 ms for compiled) are retained in the raw records, not removed. The host cache was uncontrolled and the image used an eight-file linked QCOW2 chain. P99 is omitted because 30 observations are insufficient under the benchmark policy.

| Variant | Manager-ready mean | Min–max | SD | P95 |
| --- | ---: | ---: | ---: | ---: |
| Compiled | 447.756 ms | 146.998–579.874 ms | 74.199 ms | 518.040 ms |
| Text | 456.043 ms | 43.948–525.767 ms | 102.137 ms | 515.849 ms |

See [distribution.svg](distribution.svg), paired samples, all run records, image and kernel hashes, and VM build and graph-compile serial logs. The package archives are retained in `packages/`.

## Reproduction

The source image chain is recorded in `raw/configuration.json`. Keep VM images and scratch space on a filesystem with sufficient free space. The first deployment builds the current core packages in the guest and creates the 11-unit comparison image. The second adds 512 inactive units and compiles the 523-unit graph.

```sh
mkdir -p /tmp/rynit-graph-lab
mkdir -p /tmp/rynit-graph-lab/installed/artix.fstab-package-artix-r111.qcow2
cp vm/state/installed/artix.fstab-package-artix-r111.qcow2/{vmlinuz,initramfs} \
  /tmp/rynit-graph-lab/installed/artix.fstab-package-artix-r111.qcow2/
RYNIT_LAB_STATE=/tmp/rynit-graph-lab python3 vm/lab.py --timeout 180 deploy \
  --build-in-guest --compare-guest --compare-graph --linked \
  --base vm/state/artix.fstab-package-artix-r111.qcow2 \
  --output /tmp/rynit-graph-lab/artix.graph-current.qcow2
RYNIT_LAB_STATE=/tmp/rynit-graph-lab python3 vm/lab.py --timeout 180 deploy \
  --refresh-fixtures --compare-guest --compare-graph --compare-extra-units 512 \
  --linked --base /tmp/rynit-graph-lab/artix.graph-current.qcow2 \
  --output /tmp/rynit-graph-lab/artix.graph-scale-523.qcow2
RYNIT_LAB_STATE=/tmp/rynit-graph-lab \
RYNIT_BENCHMARK_RUNS=/tmp/rynit-graph-scale-runs \
python3 benchmarks/compare.py --graph-cache --pairs 30 --timeout 90 \
  --image /tmp/rynit-graph-lab/artix.graph-scale-523.qcow2
```

QEMU used KVM and host CPU passthrough on the Ryzen 5 3600 host, with QEMU 11.1.3 and CachyOS kernel 7.3.4-1-cachyos. These are console VM results; they do not measure desktop readiness or physical GPU performance.
