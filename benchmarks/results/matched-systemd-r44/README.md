# Current Rynit and systemd comparison, r44 (30 matched pairs)

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Setup and limits

Rynit `0.1.0-44` and systemd `262.2-1` completed 30 alternated pairs with no failed boots or shutdowns. The same comparison workload starts the same mount, hostname, loopback, serial getty and three Unix-socket workers; readiness requires real replies from every worker and verifies supervisor ancestry before login. Each guest had four host-passthrough vCPUs, 4 GiB RAM, VirtIO, and the same Artix kernel and initramfs. The systemd side uses an Arch Linux root filesystem because systemd and its system userspace are not installed on the Artix guest. This root-filesystem difference limits direct attribution; do not treat it as a universal init-system ranking.

Host: Ryzen 5 3600, CachyOS kernel `7.3.4-1-cachyos`, QEMU 11.1.3/KVM. Host cache eviction and other host activity were uncontrolled. Both managers ran with a headless serial console; boot order alternated. Rynit's current release package is included. The Arch bootstrap archive was pinned by SHA-256 `9aae9261f3cbbbec396f73ca0173834f0f451e33679ad753f1a80a0dec7eeb0c` and its detached signature verified during setup. The provisioning log, systemd image hash, kernel/initramfs hashes, and raw attempts are preserved here. `source-sha256.txt` identifies the bootstrap helper used.

## Results

| Metric | Rynit median | systemd median | Paired median (Rynit − systemd) | Paired 95% median-rank interval |
| --- | ---: | ---: | ---: | ---: |
| PID 1 entry to service readiness | 21.453 ms | 245.781 ms | −224.301 ms | −227.644 to −217.873 ms |
| QEMU launch to serial login | 2290.849 ms | 2521.528 ms | −227.297 ms | −238.363 to −220.102 ms |
| PID 1 PSS / aggregate supervisor PSS | 1699 KiB | 14027 KiB | −12312 KiB | −12335 to −12280 KiB |
| Poweroff request to kernel marker | 15.525 ms | 80.368 ms | −64.070 ms | −68.610 to −59.887 ms |

The measurement counted one supervisor process in each system. Rynit reached workload readiness sooner in all 30 pairs and used less measured PID 1 and aggregate supervisor PSS in all pairs. It also powered off sooner in all pairs in this fixture. The Arch-versus-Artix root-filesystem difference is material and is disclosed rather than folded into the Artix-only comparisons. These values apply to this console graph and VM setup, not to desktop or gaming performance.

The JSON summary retains median, mean, minimum, maximum, standard deviation, P95, pair directions and intervals. P99 is omitted at n=30. See [paired distribution](distribution.svg), `samples.json` and all per-attempt serial logs in `raw/`.

## Reproduction

The project creates a disposable Arch comparison root from the pinned bootstrap, installs no systemd dependencies on the host or Artix system, and copies the current Rynit binaries into the Arch image. The same Artix kernel/initramfs boots both root filesystems. Dinit remains available in the Artix recovery image.

```sh
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 vm/lab.py --timeout 600 prepare-systemd \
  --base $HOME/.cache/rynit-vm/artix.sleep-cli-r44.qcow2 \
  --output $HOME/.cache/rynit-vm/artix.compare-systemd-r44.qcow2
RYNIT_LAB_STATE=$HOME/.cache/rynit-vm python3 benchmarks/compare.py \
  --against systemd --pairs 30 --shutdown --timeout 120 \
  --image $HOME/.cache/rynit-vm/artix.compare-systemd-r44.qcow2
```

Run ID: `compare-20261211T234844Z-211170993`. The package, report, samples, summary, plot, provisioning trace and raw serial logs are covered by `SHA256SUMS`.
