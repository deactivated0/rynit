# Optional gaming package, inactive: corrected Artix boot comparison

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

This report compares a current Rynit `0.1.0-58` Artix image with `rynit-gaming 0.1.0-21` installed but inactive against a package-free sibling. The corrected images share the exact same core Rynit package state; only the optional gaming package differs. This was a CPU and serial boot-readiness test only. No game, renderer, graphics workload, GPU test, or GPU passthrough was used.

A preliminary 30-pair run reinstalled the three core Rynit packages only in the package-present image. It was excluded from the results and retained with an explanation under [`superseded-preliminary-core-reinstall`](superseded-preliminary-core-reinstall/README.md).

## Setup and validation

Thirty matched pairs alternated which image booted first. Both variants used four host-passthrough vCPUs, 4 GiB RAM, VirtIO storage, QEMU/KVM, direct kernel boot, and `cache=none`. The guest kernel was Artix `7.3.6-artix1-1`; the host was CachyOS kernel `7.3.4-1-cachyos` on a Ryzen 5 3600, using QEMU 11.1.3. Host cache state was uncontrolled.

The two variants had equal-depth three-image QCOW2 chains and shared the same two backing images, verified by SHA-256. The package-present image was produced by installing only `rynit-gaming` in a VM overlay over the current desktop image. The package-free image is an empty sibling overlay over that same desktop image. KVM checks confirmed `rynit-gaming 0.1.0-21` was present only in the first image; both images had identical `rynit`, `rynit-tools`, and `rynit-services` versions (`0.1.0-58`). Both variants booted the same `default.target` and were measured through the serial login prompt. All 30 pairs completed; all 60 QEMU runs exited with status 0.

The Artix smoke run checked that `gaming-control.socket` and `gaming-control.service` were inactive (exit code 3) and that no `rynit-gaming` broker process existed before gaming was explicitly started. It then exercised lifecycle cleanup and orderly shutdown: root was read-only, no managed mounts remained, and QEMU exited with status 0.

## Paired results

Differences are package-present minus package-absent, so negative values mean the package-present image was faster in this sample. Intervals are 95% median-rank intervals over 30 paired differences.

| Measurement | Present median | Absent median | Paired median difference | 95% interval | Present lower / tied / higher |
|---|---:|---:|---:|---:|---:|
| PID 1 initialization | 11.0 ms | 12.0 ms | −1.0 ms | −2 to 0 ms | 17 / 4 / 9 |
| Guest target readiness | 56.0 ms | 86.0 ms | −16.0 ms | −62 to +6 ms | 20 / 0 / 10 |
| Host-observed target marker | 1,374.589 ms | 1,413.057 ms | −57.750 ms | −95.108 to +30.528 ms | 18 / 0 / 12 |
| Serial login prompt | 2,390.030 ms | 2,422.682 ms | −53.984 ms | −109.710 to −2.345 ms | 21 / 0 / 9 |

The intervals for PID 1 initialization, guest target readiness, and the host-observed target marker include zero, so they do not establish a difference. The serial login interval favors the package-present image in this sample. Because the optional service was inactive and host cache state was uncontrolled, that result is an observed association and does not show that the package improves boot. These data show no demonstrated boot penalty from merely having the package installed; they do not measure whole-system idle overhead.

## Limits

This measures boot readiness only. It does not measure settled whole-system idle CPU use, wakeups, power, game-launch latency, frame times, FPS, input latency, or Radeon behavior. Existing gaming-idle samples measure PID 1 scheduling and context switches, not whole-system wakeups. No GPU test or passthrough was performed, as requested.

## Reproduction and evidence

`configuration.json` records the exact image chains and hashes, QEMU settings, kernel and initramfs hashes, package versions, and package hash. `pairs.json`, `summary.json`, all 60 serial traces, the optional-package install transcript, package-state verification transcripts, and the inactive-state smoke transcript retain the observations. Package archives and input hashes are included. QCOW2 images remain under `/tmp/rynit-lab-state` to avoid consuming Games2 space and are not part of this report.

Prepare a package-free sibling image, then run the comparison:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-state \
python3 benchmarks/prepare_gaming_inactive.py \
  --with-gaming /tmp/rynit-lab-state/artix-r58-desktop-with-gaming-only-r58.qcow2 \
  --output /tmp/rynit-lab-state/artix-r58-desktop-without-gaming-only-r58-matched.qcow2
RYNIT_LAB_STATE=/tmp/rynit-lab-state \
RYNIT_BENCHMARK_RUNS=/tmp/rynit-lab-state/gaming-bench-results \
python3 benchmarks/gaming_inactive.py \
  --with-gaming /tmp/rynit-lab-state/artix-r58-desktop-with-gaming-only-r58.qcow2 \
  --without-gaming /tmp/rynit-lab-state/artix-r58-desktop-without-gaming-only-r58-matched.qcow2 \
  --pairs 30 --cpus 4 --memory 4096 --timeout 60 --target default.target
```

The parent `SHA256SUMS` covers every file below this result directory except itself. The superseded preliminary directory also has a separate checksum manifest for standalone verification.
