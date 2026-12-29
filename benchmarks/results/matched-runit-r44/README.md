# Current Rynit and runit comparison, r44 (30 matched pairs)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Setup

Rynit `0.1.0-44` and runit `2.3.1-2` ran the same Artix guest, kernel, initramfs, service graph, four host-passthrough vCPUs, 4 GiB memory, and disposable VirtIO writes. Both start the same mount, hostname, loopback, serial getty, and three Unix-socket workers. Readiness requires worker replies and verifies supervisor ancestry before getty. Boot order alternated over 30 pairs. Both managers were asked to power off after readiness and login; all attempts completed without errors. The primary image was flattened before timing.

Manager-to-ready begins at PID 1 entry after shared kernel/initramfs setup; it is not full boot time. Host cache eviction and other host activity were uncontrolled. Host: Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`, QEMU 11.1.3/KVM. Setup logs, kernel/initramfs hashes and flat image hash are in this report.

## Results

| Metric | Rynit median | runit median | Paired median (Rynit − runit) | Paired 95% median-rank interval |
| --- | ---: | ---: | ---: | ---: |
| PID 1 entry to service readiness | 21.403 ms | 25.138 ms | −2.462 ms | −5.970 to −1.297 ms |
| QEMU launch to serial login | 2307.213 ms | 2309.373 ms | −0.810 ms | −13.202 to +15.876 ms |
| PID 1 RSS | 3040 KiB | 656 KiB | +2384 KiB | +2380 to +2388 KiB |
| PID 1 PSS | 1633 KiB | 652 KiB | +981 KiB | +979 to +985 KiB |
| Aggregate supervisor PSS | 1633 KiB | 2346 KiB | −703 KiB | −720 to −693 KiB |
| Poweroff request to kernel marker | 15.429 ms | 1869.948 ms | −1854.298 ms | −1856.670 to −1852.514 ms |

Rynit reached service readiness sooner in 22 of 30 pairs; the paired readiness interval is below zero, indicating a small repeatable advantage on this workload. QEMU-launch-to-login did not establish a winner. runit had lower memory in PID 1 itself, while Rynit used 703 KiB less aggregate supervisor PSS. Rynit's measured poweroff path was about 1.85 seconds shorter. The poweroff result includes runit's stage-3 shutdown and filesystem behavior; it should not be generalized beyond this fixture.

Median, mean, minimum, maximum, standard deviation and P95 for all metrics are retained in `flat/summary.json`. P99 is omitted at n=30. [Paired distribution](flat/distribution.svg), paired samples and 60 raw serial traces are included.

## Reproduction

The disposable Artix guest installed the signed runit `2.3.1-2` package and retained Dinit in its recovery entry. Reproduce with:

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 vm/lab.py --timeout 240 deploy \
  --refresh-fixtures --compare-guest --compare-runit \
  --compare-candidate benchmarks/results/matched-runit-r44/rynit-0.1.0-44-x86_64.pkg.tar.zst \
  --linked --base $HOME/.cache/rynit-vm/artix.sleep-cli-r44.qcow2 \
  --output $HOME/.cache/rynit-vm/artix.compare-runit-r44.qcow2
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm PYTHONPATH=vm python3 - <<'PY'
import lab
lab.run(["qemu-img", "convert", "-O", "qcow2",
         "$HOME/.cache/rynit-vm/artix.compare-runit-r44.qcow2",
         "$HOME/.cache/rynit-vm/artix.compare-runit-r44-flat.qcow2"])
PY
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 benchmarks/compare.py \
  --against runit --pairs 30 --shutdown --timeout 90 \
  --image $HOME/.cache/rynit-vm/artix.compare-runit-r44-flat.qcow2
```

Run ID: `compare-20261211T234035Z-338344575`. `SHA256SUMS` covers the package, configuration, samples, summary, plot and raw traces.
