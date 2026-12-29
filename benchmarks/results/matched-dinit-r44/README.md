# Current Rynit and Dinit comparison, r44 (30 matched pairs)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Setup

Rynit `0.1.0-44` and Dinit ran the same Artix Linux guest, kernel, initramfs, service graph, four host-passthrough vCPUs, 4 GiB memory, and disposable VirtIO writes. Both paths used the same mount, hostname, loopback, serial getty, and three Unix-socket worker services. The readiness probe requires all worker replies and verifies supervisor ancestry before the serial getty. Boot order alternated across 30 pairs. Both managers were asked to power off after workload readiness and login. All 60 attempts and shutdowns completed successfully.

The comparison image was flattened before timing to remove QCOW2 backing-chain effects. The common manager clock starts at PID 1 entry after shared kernel/initramfs setup; manager-to-ready is not full cold boot time. Host cache eviction and other activity were uncontrolled. This is a console workload, not a desktop or gaming measurement.

Host: Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`; QEMU 11.1.3/KVM. Guest kernel/initramfs hashes, flattened image hash, sample data and all 60 serial logs are preserved in `flat/`. The candidate Rynit package is included.

## Results

| Metric | Rynit median | Dinit median | Paired median (Rynit − Dinit) | Paired 95% median-rank interval |
| --- | ---: | ---: | ---: | ---: |
| PID 1 entry to service readiness | 21.170 ms | 16.802 ms | +4.146 ms | +3.284 to +5.135 ms |
| QEMU launch to serial login | 2264.060 ms | 2256.776 ms | +7.752 ms | +1.102 to +21.341 ms |
| PID 1 RSS | 3046 KiB | 4244 KiB | −1164 KiB | −1200 to −1144 KiB |
| PID 1 PSS | 1641 KiB | 2999 KiB | −1325 KiB | −1360 to −1304 KiB |
| Poweroff request to kernel poweroff marker | 15.209 ms | 1034.149 ms | −1018.805 ms | −1021.920 to −1015.627 ms |

In this measured workload, Rynit reached the service-ready marker later than Dinit in 29 of 30 pairs; one pair was faster. The readiness interval is above zero, so this sample establishes a small repeatable Dinit advantage for this workload. Rynit used less PID 1 memory in every pair and completed its measured poweroff path about one second sooner. These results do not establish a universal performance ranking; they identify service-readiness scheduling/dispatch as an optimization target.

The study contains 30 pairs. It reports median, mean, minimum, maximum, standard deviation, P95, and paired median-rank intervals in `flat/summary.json`. P99 is omitted because 30 observations do not support a useful P99 estimate. [Paired distribution](flat/distribution.svg). A separate one-pair syscall trace is preserved for diagnosis; it is not used for timing claims. [Trace notes and files](profile/README.md).

## Reproduction

The comparison was built and run from the project harness. The base image and flattened test image are stored in `$HOME/.cache/rynit-vm`; use a compatible existing Artix lab image if reproducing on another machine. The Rynit package is included here.

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 vm/lab.py --timeout 180 deploy \
  --refresh-fixtures --compare-guest \
  --compare-candidate benchmarks/results/matched-dinit-r44/rynit-0.1.0-44-x86_64.pkg.tar.zst \
  --linked --base $HOME/.cache/rynit-vm/artix.gaming-topology.qcow2 \
  --output $HOME/.cache/rynit-vm/artix.compare-dinit-r44.qcow2
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm PYTHONPATH=vm python3 - <<'PY'
import lab
lab.run(["qemu-img", "convert", "-O", "qcow2",
         "$HOME/.cache/rynit-vm/artix.compare-dinit-r44.qcow2",
         "$HOME/.cache/rynit-vm/artix.compare-dinit-r44-flat.qcow2"])
PY
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 benchmarks/compare.py \
  --against dinit --pairs 30 --shutdown --timeout 90 \
  --image $HOME/.cache/rynit-vm/artix.compare-dinit-r44-flat.qcow2
```

The 30-pair run ID is `compare-20261211T230735Z-490552130`; all source serial traces remain in `benchmarks/runs/` and are copied into this report. The VM remains isolated, and Dinit stays available as the recovery entry.

`SHA256SUMS` covers this report's copied package, samples, summary and raw serial traces.
