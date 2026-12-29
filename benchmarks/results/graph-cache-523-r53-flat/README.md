# Current Artix graph-cache scale comparison, flattened image

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This is a separate 30-pair repeat of the 523-unit current-source comparison. It uses the same Rynit `0.1.0-53` package, graph, kernel, initramfs, VM resources, and readiness workload as the [linked-image run](../graph-cache-523-r53/README.md), but first flattened the QCOW2 backing chain into one image on `/tmp`. All pairs completed with zero failures; all raw attempts and outliers are retained.

| Metric | Compiled median | Text median | Paired compiled − text median | 95% median-rank interval |
| --- | ---: | ---: | ---: | ---: |
| PID 1 entry to service readiness | 17.789 ms | 33.425 ms | −17.023 ms | −19.899 to −13.471 ms |
| QEMU launch to login readiness | 2,274.661 ms | 2,298.553 ms | −17.728 ms | −35.528 to +0.479 ms |
| PID 1 read calls at readiness | 2,253 | 3,280 | −1,027 | −1,027 to −1,026 |
| PID 1 PSS | 3,248 KiB | 3,182.5 KiB | +66.5 KiB | +64 to +68 KiB |

Compiled loading was faster in all 30 manager-to-ready pairs, with a paired median gain of 17.023 ms and an interval that excludes zero. Login readiness does not establish a difference, and compiled loading used 66.5 KiB more PID 1 PSS at the paired median. These measurements support the compiled cache for this larger graph when manager readiness is the priority and the small memory cost is acceptable. They do not establish a general win for all graphs or systems. Keep text as the default for small or ordinary graphs; the separate 11-unit test did not show a timing benefit. The same 523-unit workload on a linked image had a confidence interval crossing zero, so keep image-layout results separate. Host caches were not evicted. P99 is omitted because 30 samples are insufficient.

| Variant | Manager-ready mean | Min–max | SD | P95 |
| --- | ---: | ---: | ---: | ---: |
| Compiled | 17.499 ms | 9.586–30.145 ms | 5.979 ms | 29.272 ms |
| Text | 34.054 ms | 28.952–42.929 ms | 3.783 ms | 42.738 ms |

See [distribution.svg](distribution.svg), paired samples, all run records, image and kernel hashes, and package and graph-compile evidence. Package archives are in `packages/`.

## Reproduction

Follow the linked-image report to build the current package and 523-unit graph. Flatten that image, copy the matching extracted kernel and initramfs to the new image's `installed/` directory, then run the A/B:

```sh
RYNIT_LAB_STATE=/tmp/rynit-graph-lab PYTHONPATH=vm python3 - <<'PY'
import lab
lab.run([
    "qemu-img", "convert", "-O", "qcow2",
    "/tmp/rynit-graph-lab/artix.graph-scale-523.qcow2",
    "/tmp/rynit-graph-lab/artix.graph-scale-523-flat.qcow2",
])
PY
mkdir -p /tmp/rynit-graph-lab/installed/artix.graph-scale-523-flat.qcow2
cp /tmp/rynit-graph-lab/installed/artix.graph-scale-523.qcow2/{vmlinuz,initramfs} \
  /tmp/rynit-graph-lab/installed/artix.graph-scale-523-flat.qcow2/
RYNIT_LAB_STATE=/tmp/rynit-graph-lab \
RYNIT_BENCHMARK_RUNS=/tmp/rynit-graph-scale-flat-runs \
python3 benchmarks/compare.py --graph-cache --pairs 30 --timeout 90 \
  --image /tmp/rynit-graph-lab/artix.graph-scale-523-flat.qcow2
```

The linked and flattened images share the Artix kernel and initramfs, verified by their hashes in each configuration. This remained a headless console VM benchmark; it does not measure graphical desktop or physical GPU performance.
