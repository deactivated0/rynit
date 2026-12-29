# Current Artix Rynit/runit comparison, flattened 11-unit workload

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Thirty alternating paired boots compared Rynit `0.1.0-53` with runit `2.3.1-2` on the same flattened Artix root, kernel, initramfs, VirtIO devices, VM resources, and 11-unit console workload. The workload required mounts, hostname, loopback, three supervised workers, and serial getty readiness. The image chain contains the flat base and one small disposable overlay. All 30 pairs completed without failure; all raw traces, attempt JSON, paired samples, configuration hashes, and package/build evidence are retained.

| Metric | Rynit median | runit median | Paired Rynit − runit median | 95% median-rank interval |
| --- | ---: | ---: | ---: | ---: |
| PID 1 entry to service readiness | 8.467 ms | 25.129 ms | −15.676 ms | −18.927 to −12.556 ms |
| QEMU launch to login readiness | 2,308.902 ms | 2,313.986 ms | +1.147 ms | −8.644 to +8.317 ms |
| PID 1 read calls at readiness | 2,239 | 2,218 | +21 | +20 to +21 |
| PID 1 PSS | 1,600 KiB | 652 KiB | +946.5 KiB | +944 to +948 KiB |
| Aggregate supervisor PSS | 1,600 KiB | 2,050 KiB | −452 KiB | −461 to −450 KiB |

For this specific flat-image console workload, Rynit reached the service-ready marker 15.676 ms sooner at the paired median; the interval excludes zero. Login readiness shows no established difference. Rynit used about 452 KiB less aggregate supervisor PSS, although PID 1 alone used more than runit's PID 1. This result differs from the separate deeply layered r53 comparison and is not combined with it. It does not establish a universal performance advantage. P99 is omitted because 30 observations are insufficient under the benchmark policy.

| Variant | Manager-ready mean | Min–max | SD | P95 |
| --- | ---: | ---: | ---: | ---: |
| Rynit | 9.594 ms | 6.491–17.737 ms | 3.156 ms | 15.861 ms |
| runit | 25.978 ms | 16.807–42.375 ms | 5.748 ms | 38.344 ms |

A separate three-pair per-unit diagnostic measured Rynit manager initialization at 1 ms; loopback and mounts were ready at 5–6 ms, hostname at 3–7 ms, and the three workers plus getty at 5–8 ms. These diagnostic samples are not combined with the 30-pair result. See [profile details](profile/README.md), [paired plot](distribution.svg), all run records, image and kernel hashes, and VM staging trace.

## Reproduction

Follow the [11-unit graph-cache reproduction](../graph-cache-r53/README.md) to create `artix.graph-current.qcow2`. Flatten it and copy the matching kernel and initramfs, then stage runit and collect the matched pairs:

```sh
RYNIT_LAB_STATE=/tmp/rynit-graph-lab PYTHONPATH=vm python3 - <<'PY'
import lab
lab.run([
    "qemu-img", "convert", "-O", "qcow2",
    "/tmp/rynit-graph-lab/artix.graph-current.qcow2",
    "/tmp/rynit-graph-lab/artix.graph-current-flat.qcow2",
])
PY
mkdir -p /tmp/rynit-graph-lab/installed/artix.graph-current-flat.qcow2
cp /tmp/rynit-graph-lab/installed/artix.graph-current.qcow2/{vmlinuz,initramfs} \
  /tmp/rynit-graph-lab/installed/artix.graph-current-flat.qcow2/
RYNIT_LAB_STATE=/tmp/rynit-graph-lab python3 vm/lab.py --timeout 180 deploy \
  --refresh-fixtures --compare-guest --compare-runit --linked \
  --base /tmp/rynit-graph-lab/artix.graph-current-flat.qcow2 \
  --output /tmp/rynit-graph-lab/artix.compare-runit-flat-11.qcow2
RYNIT_LAB_STATE=/tmp/rynit-graph-lab \
RYNIT_BENCHMARK_RUNS=/tmp/rynit-runit-flat-11-runs \
python3 benchmarks/compare.py --against runit --pairs 30 --timeout 90 \
  --image /tmp/rynit-graph-lab/artix.compare-runit-flat-11.qcow2
```

The host was a Ryzen 5 3600 running CachyOS kernel 7.3.4-1-cachyos; QEMU was 11.1.3 with four KVM vCPUs and 4096 MiB RAM. Host cache state was uncontrolled. This is a console VM result, not a graphical desktop or gaming measurement.
