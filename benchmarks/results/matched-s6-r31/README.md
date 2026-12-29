# Current Rynit and s6 comparison (30 matched pairs)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Setup and integrity

Rynit `0.1.0-31` and s6 `2.15.1.1-1` with s6-rc `0.8.0.2-2` ran the same
Artix Linux guest, kernel, initramfs, service graph, four host-passthrough
vCPUs, 4 GiB guest memory and disposable VirtIO writes. The workload starts
the same mount, hostname, loopback, serial getty and three Unix-socket worker
services. Readiness requires successful replies from every worker and correct
supervisor ancestry. Pair order alternated. Each run included a native manager
poweroff after service readiness and serial login.

Host: AMD Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`, QEMU 11.1.3/KVM.
Guest kernel: Artix `7.3.7-artix1-1`. The comparison disk is a standalone
QCOW2 image with no backing chain. The same image and kernel/initramfs were
used for both managers. Host cache eviction and unrelated host activity were
uncontrolled. The run used snapshot writes. The filesystem was repaired with
`e2fsck -f -y` inside a separate helper VM; the unmounted guest filesystem
check exited 0. All 60 timing traces contain no journal replay or orphan cleanup.
The image integrity check passed. The Dinit recovery entry was also booted on
the resulting image and emitted `DINIT_RECOVERY_READY`.

## Results

| Metric | Rynit median | s6 median | Paired median (Rynit − s6) |
| --- | ---: | ---: | ---: |
| Manager entry to workload readiness | 157.9 ms | 333.2 ms | -223.4 ms |
| QEMU launch to serial login | 3237.7 ms | 3428.9 ms | -270.7 ms |
| PID 1 PSS | 1627.5 KiB | 569.5 KiB | +1059.5 KiB |
| Aggregate supervisor PSS | 1627.5 KiB | 4311.5 KiB | -2674.5 KiB |
| Native poweroff request to kernel marker | 230.5 ms | 3667.0 ms | -3387.6 ms |

The paired readiness median-rank 95% interval was **-352.0 to
+32.2 ms**, which includes zero; this test does not establish
a repeatable readiness winner. The paired login interval was **-591.2
to +136.4 ms**, also including zero. Rynit used less aggregate
supervisor PSS in all 30 pairs (median paired difference -2674.5
KiB). Rynit powered off faster in all 30 pairs on this exact workload; that
measurement includes each manager's normal service shutdown path and should
not be generalized to other service sets.

[Paired distribution plot](distribution.svg) · Configuration ·
Samples · Statistics ·
All 60 raw serial traces and per-attempt JSON

## Excluded attempts and reproduction

The earlier linked-image s6 attempt (`compare-20261210T192828Z-288132044`)
and the initial flattened attempt (`compare-20261210T195828Z-972883764`) are
retained under `benchmarks/runs/` but are not included in this report. The first
non-snapshot clean-up boot also timed out in initramfs before repair; its serial
trace is `filesystem-clean-timeout.serial`. The
former showed periodic ext4 journal recovery and had missing serial files for
two attempts; the latter was interrupted after a timed-out dirty-filesystem
boot. The filesystem was repaired and the 30-pair series rerun from a clean,
standalone image. No failed or slow samples from the final series were removed.

From the repository root, stage the service graph and signed Artix s6 packages
on the already flattened Rynit/Dinit base:

```sh
python3 vm/lab.py --timeout 90 deploy --refresh-fixtures --compare-guest \
  --compare-s6 --linked --base vm/state/artix.compare-dinit-r31-flat.qcow2 \
  --output vm/state/artix.compare-s6-r31-linked.qcow2
PYTHONPATH=vm python3 - <<'PY'
import lab
lab.run(["qemu-img", "convert", "-O", "qcow2",
         "vm/state/artix.compare-s6-r31-linked.qcow2",
         "vm/state/artix.compare-s6-r31-flat.qcow2"])
PY
python3 benchmarks/repair_image.py vm/state/artix.compare-s6-r31-flat.qcow2
python3 benchmarks/compare.py --against s6 --pairs 30 --shutdown --timeout 60 \
  --image vm/state/artix.compare-s6-r31-flat.qcow2
python3 benchmarks/compare_plot.py \
  benchmarks/runs/compare-<run-id>/samples.json distribution.svg
```

`repair_image.py` boots a clean Artix helper as `/dev/vda1`, attaches the
target as an unmounted SCSI disk, checks and repairs its ext4 filesystem inside
the helper VM, then verifies the QCOW2 image. The helper uses a snapshot; only
the requested target VM image is changed. The repair-tool validation trace,
filesystem repair trace, initial clean-up timeout, and image check
are retained with this report. The repair utility was also run against a disposable dirty overlay; e2fsck replayed its journal, modified it, and exited 0 (setup trace, repair trace).

Run directory: `compare-20261210T201234Z-630780742`. Its configuration records
the disk-chain SHA256 and kernel/initramfs hashes. `SHA256SUMS` covers this
report's configuration, samples, plots, setup and recovery evidence, and every
raw trace.

This is a console workload, not a desktop or gaming benchmark. Physical GPU,
FPS, frame-time and input-latency measurements require native RX 590 access or
suitable GPU passthrough.
