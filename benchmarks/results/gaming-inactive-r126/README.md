# Inactive gaming package boot comparison, r126

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This compares the same Artix/Rynit VM image with `rynit-gaming` installed and with that optional package removed. The gaming socket was not enabled in either image; the tested target was `default.target`. Thirty pairs alternated which image booted first. Each QEMU run used a disposable snapshot overlay, four host-passthrough vCPUs, 4 GiB RAM, VirtIO disk/network, and direct kernel boot. The Artix guest used kernel `7.3.8-artix1-1`; the host was CachyOS kernel `7.3.4-1-cachyos` on a Ryzen 5 3600. QEMU was 11.1.3.

## Results

Differences below are installed gaming package minus removed package. Readiness uses the guest PID 1 timer; the other two timings include QEMU and serial-console transport.

| Measurement | With package, median | Without, median | Paired median difference (95% rank interval) |
|---|---:|---:|---:|
| PID 1 initialization | 13 ms | 13 ms | −0.5 ms [−1, +2] |
| `default.target` readiness | 60.5 ms | 105.5 ms | −26.5 ms [−63, −11] |
| Host target signal | 1,527 ms | 1,407 ms | +143 ms [+59, +683] |
| Serial login | 2,451 ms | 2,412 ms | +74 ms [−11, +110] |

All 30 pairs completed. In this run the installed package did not increase measured PID 1 initialization or guest target readiness; target readiness was lower with the package installed. The reason for that apparent readiness advantage is not isolated, so it is not attributed to gaming. The host and serial measures show more noise and do not support a claim of zero total boot impact. Host caches were not evicted, and background host activity was uncontrolled.

This is a boot-time comparison of an installed but inactive package. It does not measure settled idle CPU, wakeups, aggregate memory after long idle, frame times, or physical GPU performance. RX 590 gaming performance still requires native execution or suitable GPU passthrough.

## Reproduction

Create the with-package image in the disposable Artix guest using `vm/lab.py deploy --build-in-guest --with-extras all`. Create and verify the linked without-package overlay inside the disposable VM with:

```sh
benchmarks/prepare_gaming_inactive.py \
  --with-gaming /path/to/artix.with-gaming.qcow2 \
  --output /path/to/artix.without-gaming.qcow2
```

With both paths available, run:

```sh
RYNIT_BENCHMARK_RUNS=/path/with/space \
benchmarks/gaming_inactive.py \
  --with-gaming /path/to/artix.with-gaming.qcow2 \
  --without-gaming /path/to/artix.without-gaming.qcow2 \
  --pairs 30 --target default.target
```

The exact image and backing-chain hashes, per-pair outcomes, summary statistics, and all 60 serial traces are retained in this directory. `remove-gaming.serial` records the in-guest package removal. The QCOW2 images themselves were held in `/tmp/rynit-lab-r126` because the Games2 filesystem had insufficient free space to preserve another multi-gigabyte development image.
