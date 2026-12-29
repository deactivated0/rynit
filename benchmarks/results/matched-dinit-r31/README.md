# Current Rynit and Dinit comparison (30 matched pairs)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Test setup

Rynit `0.1.0-31` and Dinit `0.23.0-1` ran the same Artix Linux guest, kernel,
initramfs, service graph, four host-passthrough vCPUs, 4 GiB memory, and
disposable VirtIO writes. The comparison workload starts the same mount,
hostname, loopback, serial getty, and three Unix-socket worker services. The
readiness probe checks all worker replies and supervisor ancestry before
getty starts. Boot order alternated across 30 matched pairs. The test also
requested each manager's native poweroff after workload readiness and login.
The package setup trace verifies the installed versions.

Host: AMD Ryzen 5 3600, kernel `7.3.4-1-cachyos`, QEMU 11.1.3/KVM. The same
Linux kernel and initramfs hashes were used in both disk-layout runs. Host
cache eviction and other host activity were uncontrolled. The common boot
clock starts immediately before PID 1 handoff. Memory is sampled at service
readiness. These are console-workload results.

## Flattened disk result

The primary series uses a standalone QCOW2 image converted from the packaged
Artix guest, with no backing chain. All 30 pairs completed, all 60 shutdowns
completed, and no attempts failed.

| Metric | Rynit median | Dinit median | Paired median (Rynit − Dinit) |
| --- | ---: | ---: | ---: |
| Manager entry to service readiness | 88.5 ms | 99.2 ms | +9.3 ms |
| QEMU launch to login prompt | 3792 ms | 3851 ms | +66 ms |
| PID 1 PSS | 1627 KiB | 3007 KiB | −1377 KiB |
| Native poweroff request to kernel marker | 352 ms | 1768 ms | −1437 ms |

The readiness paired median-rank interval was **−22.3 to +39.4 ms**; this
study does not establish a repeatable readiness winner. Rynit used less PID 1
PSS in all 30 pairs. Rynit's shutdown was faster in all 30 pairs on this
Artix image and workload. That measurement includes each manager's normal
shutdown path and distribution hooks; it should not be generalized to every
configuration. Full samples and statistics · [Paired plot](flat/distribution.svg) · 60 raw traces and checksums

## Disk-layout sensitivity

The same comparison image was also run before flattening, with a 15-image
QCOW2 backing chain. It produced 30 complete pairs with no failures. Median
manager-to-ready times were 599.5 ms for Rynit and 580.1 ms for Dinit; the
paired median was +62.8 ms, with a median-rank interval from −38.2 to
+123.3 ms. Flattening reduced median readiness time by about 511 ms for Rynit
and 481 ms for Dinit, and the paired difference narrowed to +9.3 ms. This
shows the layered development image materially affected absolute startup
times. Both runs are retained; the flat-image result is the primary
comparison. Deep-chain samples and configuration · [Paired plot](deep-chain/distribution.svg) · 60 raw traces and checksums

## Reproduction

From the repository root, make a fresh comparison fixture on the current
Artix image:

```sh
python3 vm/lab.py --timeout 90 deploy --refresh-fixtures --compare-guest \
  --linked --base vm/state/artix.fstab-identifiers-r6.qcow2 \
  --output vm/state/artix.compare-dinit-r31.qcow2
```

The deep-chain run is reproduced directly with:

```sh
python3 benchmarks/compare.py --against dinit --pairs 30 --shutdown \
  --image vm/state/artix.compare-dinit-r31.qcow2
```

For the primary single-image result, flatten the fixture first, then benchmark
the flattened image. `lab.run` uses the repository's pinned QEMU tools:

```sh
PYTHONPATH=vm python3 - <<'PY'
import lab
lab.run(["qemu-img", "convert", "-O", "qcow2",
         "vm/state/artix.compare-dinit-r31.qcow2",
         "vm/state/artix.compare-dinit-r31-flat.qcow2"])
PY
python3 benchmarks/compare.py --against dinit --pairs 30 --shutdown \
  --image vm/state/artix.compare-dinit-r31-flat.qcow2
python3 benchmarks/compare_plot.py \
  benchmarks/runs/compare-<run-id>/samples.json distribution.svg
```

Run directories preserve all 60 raw serial traces, per-attempt JSON, paired
samples, summary statistics, configuration, image-chain hashes, and kernel /
initramfs hashes. They are stored on the Games2-backed `benchmarks/runs`
directory. The corresponding raw directories, with all 60 serial traces per
series, are flattened and
deep-chain. The run IDs are:

- Flattened: `compare-20261210T191210Z-155205982`
- Deep chain: `compare-20261210T185511Z-058854313`

These are not desktop or gaming benchmarks. Physical GPU and frame-time
measurement still requires native hardware access or suitable GPU passthrough.
