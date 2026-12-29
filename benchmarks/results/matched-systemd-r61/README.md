# Current-source Rynit 0.1.0-61 versus systemd

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Thirty alternating paired boots completed with zero failed attempts. The comparison uses systemd `262.2-1` on an Arch root, and production Rynit `0.1.0-61` copied from the Artix build into that same Arch image. Both sides use Artix kernel `7.3.8-artix1-1`, the same initramfs, 4 vCPUs, 4096 MiB guest memory, QEMU 11.1.3/KVM and `cache=none`. The workload waits for mounts, hostname, loopback, three supervised Unix-socket workers and the serial getty. The Arch userspace is the disclosed compatibility difference; this comparison is not an Artix systemd installation.

The host was a Ryzen 5 3600 on CachyOS kernel `7.3.4-1-cachyos`. Host caches were uncontrolled. The first provisioning attempt stopped before any comparison samples because saved boot files were from kernel 7.3.6 while the Artix root had 7.3.8 modules. I exported the matching kernel and initramfs from the guest, confirmed the kernel version, and then provisioned the Arch image successfully. The retained `kernel-export.serial` and successful `provision.serial` document the corrected path.

## Results

| Metric | Rynit median (mean; min–max; SD; P95) | systemd median (mean; min–max; SD; P95) |
|---|---:|---:|
| Manager to workload ready (ms) | 9.649 (10.563; 7.914–19.531; 2.919; 17.694) | 222.992 (224.729; 210.845–246.879; 9.160; 240.744) |
| Serial login ready (ms) | 2,480.451 (2,488.310; 2,447.212–2,574.246; 31.608; 2,548.960) | 2,688.393 (2,736.404; 2,633.995–3,424.082; 155.981; 3,074.562) |
| PID 1 PSS (KiB) | 1,851 (1,855.833; 1,779–1,947; 59.204; 1,945) | 13,871 (13,857.633; 13,729–13,947; 49.951; 13,915) |

| Paired measure (Rynit minus systemd) | Median difference | 95% median-rank interval | Pairs favoring Rynit |
|---|---:|---:|---:|
| Manager to workload ready | −213.198 ms | [−216.529, −206.725] ms | 30/30 |
| Serial login ready | −212.234 ms | [−237.162, −183.829] ms | 30/30 |
| PID 1 PSS | −12,001.5 KiB | [−12,058, −11,949] KiB | 30/30 |

Both readiness intervals favored Rynit in this console fixture. The result applies to the recorded Artix-kernel/Arch-root image and workload. P99 is omitted because 30 samples are below the project's P99 threshold. The initial boot-only run did not measure shutdown; a separate paired shutdown run follows. Neither run measures graphical readiness. No game, GPU test, or passthrough was used. Dinit recovery remains verified on the separate Artix images documented in the [r61 Dinit](../matched-dinit-r61/README.md), [s6](../matched-s6-r61/README.md), [OpenRC](../matched-openrc-r61/README.md) and [runit](../matched-runit-r61/README.md) reports; the Arch systemd root is not a Dinit recovery image.

## Orderly shutdown comparison

A separate 30-pair run used the same image and VM configuration with native shutdown enabled. All 30 boots and poweroffs completed for both managers. Rynit's serial trace confirmed `forced=false`, root read-only and zero managed mounts remaining in every pair. The systemd shutdown hook confirmed root read-only in all 30 runs.

| Metric | Rynit median (mean; min–max; SD; P95) | systemd median (mean; min–max; SD; P95) |
|---|---:|---:|
| Request to kernel poweroff (ms) | 15.464 (16.547; 12.127–30.884; 4.486; 27.482) | 81.725 (82.242; 69.940–96.703; 7.387; 95.937) |

| Paired measure (Rynit minus systemd) | Median difference | 95% median-rank interval | Pairs favoring Rynit |
|---|---:|---:|---:|
| Request to kernel poweroff | −64.909 ms | [−70.173, −60.583] ms | 30/30 |

The shutdown samples, configuration and traces are preserved under `shutdown/raw/`, with a separate [`shutdown/distribution.svg`](shutdown/distribution.svg). This shutdown result has the same Arch-userspace limitation as the boot comparison and is a VM fixture measurement.

## Reproduction

The historical Artix base and Arch comparison image were staged in `/tmp/rynit-compare-r61`; only compact logs and traces are retained because Games2 had about 531 MiB free. Those VM images are not retained. The commands below place new VM state and benchmark output on Games2; rebuilding the base creates a new experiment, not an exact replay of the archived samples.

```sh
mkdir -p vm/state/rynit-r61/arch-bootstrap
cp vm/state/arch-bootstrap/rootfs.tar.zst vm/state/arch-bootstrap/rootfs.tar.zst.sig \
  vm/state/rynit-r61/arch-bootstrap/

RYNIT_LAB_STATE=vm/state/rynit-r61 PYTHONPATH=vm \
  python vm/lab.py --timeout 120 export \
  --image vm/state/rynit-r61/artix.r61.base.qcow2

RYNIT_LAB_STATE=vm/state/rynit-r61 PYTHONPATH=vm \
  python vm/lab.py --timeout 180 prepare-systemd \
  --base vm/state/rynit-r61/artix.r61.base.qcow2 \
  --output vm/state/rynit-r61/artix.r61.systemd.qcow2

RYNIT_LAB_STATE=vm/state/rynit-r61 \
RYNIT_BENCHMARK_RUNS=benchmarks/runs/matched-systemd-r61 PYTHONPATH=vm \
  python benchmarks/compare.py \
  --image vm/state/rynit-r61/artix.r61.systemd.qcow2 \
  --against systemd --pairs 30 --timeout 120

RYNIT_LAB_STATE=vm/state/rynit-r61 \
RYNIT_BENCHMARK_RUNS=benchmarks/runs/matched-systemd-r61 PYTHONPATH=vm \
  python benchmarks/compare.py \
  --image vm/state/rynit-r61/artix.r61.systemd.qcow2 \
  --against systemd --pairs 30 --timeout 120 --shutdown
```

If the temporary base is gone, rebuilding it produces a new experiment; do not combine those samples with this run or call them an exact reproduction. The exact Arch root, matching kernel and initramfs hashes, host, and VM settings are in `raw/configuration.json`. Every comparison attempt, serial trace, paired plot, provisioning trace and source/evidence checksum is retained here. `SOURCE_SHA256SUMS` identifies the comparison and provisioning source; the production Rynit source is recorded in the r61 package source manifest. `SHA256SUMS` covers the report evidence. The Arch bootstrap tarball digest is `9aae9261f3cbbbec396f73ca0173834f0f451e33679ad753f1a80a0dec7eeb0c` and is verified by the provisioning script.
