# Current Rynit and s6 comparison, r44 (30 matched pairs)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Setup

Rynit `0.1.0-44` and s6 ran the same Artix guest, kernel, initramfs, service graph, four host-passthrough vCPUs, 4 GiB memory, and disposable VirtIO writes. The matched graph starts the same mount, hostname, loopback, serial getty, and three Unix-socket workers. Readiness requires all worker replies and verifies supervisor ancestry before the getty. Boot order alternated over 30 pairs. Both managers were asked to power off after readiness and login. All 60 boots and shutdowns completed successfully. The guest setup serial shows signed Artix packages `s6 2.15.1.1-1`, `s6-rc 0.8.0.2-2`, `execline 2.10.0.0-1`, `skalibs 2.16.0.0-1`, and `s6-linux-init 1.2.0.2-2`.

The primary comparison used a flattened QCOW2 image. Manager-to-ready is measured from PID 1 entry after shared kernel/initramfs setup; it is not full boot time. Host cache eviction and other activity were uncontrolled. Host: Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`, QEMU 11.1.3/KVM. Kernel/initramfs and flat disk hashes are in `flat/configuration.json`.

## Flattened-image results

| Metric | Rynit median | s6 median | Paired median (Rynit − s6) | Paired 95% median-rank interval |
| --- | ---: | ---: | ---: | ---: |
| PID 1 entry to service readiness | 21.089 ms | 49.465 ms | −29.073 ms | −30.631 to −26.855 ms |
| QEMU launch to serial login | 2381.548 ms | 2420.394 ms | −33.868 ms | −52.542 to −14.201 ms |
| PID 1 RSS | 3040 KiB | 2216 KiB | +830 KiB | +820 to +852 KiB |
| PID 1 PSS | 1633 KiB | 566 KiB | +1072 KiB | +1067 to +1073 KiB |
| Aggregate supervisor PSS | 1633 KiB | 4285 KiB | −2644 KiB | −2647 to −2632 KiB |
| Native poweroff request to kernel marker | 15.905 ms | 3044.680 ms | −3027.724 ms | −3029.748 to −3026.463 ms |

Rynit reached service readiness sooner in all 30 pairs for this workload. It used more memory inside PID 1 itself, while the aggregate supervisor footprint was lower. Its measured poweroff path was about 3.03 seconds shorter at the paired median. The shutdown difference is specific to this native-shutdown setup, which uses s6-linux-init's shutdown chain. These results do not prove a universal ranking or desktop/gaming performance.

The report retains median, mean, minimum, maximum, standard deviation and P95 at n=30; P99 is omitted because this sample size does not support a useful P99 estimate. See `flat/summary.json` and the [paired distribution](flat/distribution.svg).

## Layered-image pilot retained

Before flattening, a one-pair smoke comparison completed on the linked setup image: Rynit 101.270 ms and s6 65.795 ms manager-to-ready. It is not included in the primary statistics; it documents why the final timing series was flattened and must not be read as a competitor result. The per-attempt logs and config are retained in `layered-smoke/`.

## Reproduction

The comparison image was based on the current Artix package image, and the project harness installed the signed s6 stack inside the disposable guest. The Dinit recovery entry remained installed. Rebuild and run with:

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 vm/lab.py --timeout 240 deploy \
  --refresh-fixtures --compare-guest --compare-s6 \
  --compare-candidate benchmarks/results/matched-s6-r44/rynit-0.1.0-44-x86_64.pkg.tar.zst \
  --linked --base $HOME/.cache/rynit-vm/artix.sleep-cli-r44.qcow2 \
  --output $HOME/.cache/rynit-vm/artix.compare-s6-r44.qcow2
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm PYTHONPATH=vm python3 - <<'PY'
import lab
lab.run(["qemu-img", "convert", "-O", "qcow2",
         "$HOME/.cache/rynit-vm/artix.compare-s6-r44.qcow2",
         "$HOME/.cache/rynit-vm/artix.compare-s6-r44-flat.qcow2"])
PY
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 benchmarks/compare.py \
  --against s6 --pairs 30 --shutdown --timeout 90 \
  --image $HOME/.cache/rynit-vm/artix.compare-s6-r44-flat.qcow2
```

Run ID: `compare-20261211T232714Z-798075560`. All raw attempts, per-run JSON, deployment serial and candidate package are archived here and covered by `SHA256SUMS`.
