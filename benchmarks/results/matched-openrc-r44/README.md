# Current Rynit and OpenRC comparison, r44 (30 matched pairs)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Setup

Rynit `0.1.0-44` and OpenRC `0.64.4-1` ran the same Artix guest, kernel, initramfs, service graph, four host-passthrough vCPUs, 4 GiB memory, and disposable VirtIO writes. The matched graph starts the same mount, hostname, loopback, serial getty, and three Unix-socket workers. Readiness requires actual worker replies and verifies supervisor ancestry before the getty. Boot order alternated over 30 pairs. Both managers were asked to power off after workload readiness and login. All 60 boots and shutdowns completed; every attempt is retained.

The comparison used one flattened QCOW2 image. Manager-to-ready begins at PID 1 entry after shared kernel/initramfs setup, so it is not full boot time. Host cache eviction and unrelated host work were uncontrolled. Host: Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`, QEMU 11.1.3/KVM. Package install/setup output and kernel, initramfs, and disk hashes are archived.

## Results

| Metric | Rynit median | OpenRC median | Paired median (Rynit − OpenRC) | Paired 95% median-rank interval |
| --- | ---: | ---: | ---: | ---: |
| PID 1 entry to service readiness | 20.879 ms | 139.116 ms | −117.220 ms | −121.652 to −114.965 ms |
| QEMU launch to serial login | 2299.422 ms | 2442.681 ms | −146.187 ms | −173.212 to −128.003 ms |
| PID 1 PSS | 1633 KiB | 284 KiB | +1349 KiB | +1346 to +1358 KiB |
| Aggregate supervisor PSS | 1633 KiB | 2687 KiB | −1053 KiB | −1054 to −1045 KiB |
| Poweroff request to kernel marker | 16.267 ms | 796.773 ms | −780.856 ms | −800.528 to −775.168 ms |

Rynit reached readiness sooner in all 30 pairs on this fixture. Its PID 1 PSS was higher, while aggregate supervisor PSS was lower. The measured Rynit poweroff path was about 781 ms shorter at the paired median. OpenRC's serial traces contain substantial high outliers in both manager-to-ready and login timing; none were removed. The paired readiness interval remains below zero despite those values. This comparison is specific to the service graph and OpenRC's Artix initialization path; it does not establish a universal ranking or desktop/gaming performance.

The full summary reports median, mean, minimum, maximum, standard deviation and P95 for 30 observations. P99 is not reported because the sample size is insufficient. See `flat/summary.json`, `flat/samples.json`, raw attempts and [paired distribution](flat/distribution.svg).

## Reproduction

The disposable guest setup installed the signed Artix OpenRC package and `libeinfo`; Dinit remained available in the recovery entry. Reproduce with:

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 vm/lab.py --timeout 240 deploy \
  --refresh-fixtures --compare-guest --compare-openrc \
  --compare-candidate benchmarks/results/matched-openrc-r44/rynit-0.1.0-44-x86_64.pkg.tar.zst \
  --linked --base $HOME/.cache/rynit-vm/artix.sleep-cli-r44.qcow2 \
  --output $HOME/.cache/rynit-vm/artix.compare-openrc-r44.qcow2
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm PYTHONPATH=vm python3 - <<'PY'
import lab
lab.run(["qemu-img", "convert", "-O", "qcow2",
         "$HOME/.cache/rynit-vm/artix.compare-openrc-r44.qcow2",
         "$HOME/.cache/rynit-vm/artix.compare-openrc-r44-flat.qcow2"])
PY
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 benchmarks/compare.py \
  --against openrc --pairs 30 --shutdown --timeout 90 \
  --image $HOME/.cache/rynit-vm/artix.compare-openrc-r44-flat.qcow2
```

Run ID: `compare-20261211T233427Z-129001432`. All report artifacts, including outlier samples and per-attempt serial logs, are covered by `SHA256SUMS`.
