# Current-source Rynit versus systemd, matched console workload

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Rynit was built from the current repository source inside Artix; the core package check passed 145 tests, and all seven split packages were installed. Systemd was `262.2-1` in an Arch Linux root filesystem. Artix does not support systemd as an init choice, so this comparison uses the Arch root with the same Artix kernel `7.3.8-artix1-1` and initramfs for both managers. The host was a Ryzen 5 3600 running CachyOS kernel `7.3.4-1`; QEMU 11.1.3/KVM used four host-passthrough vCPUs and 4 GiB RAM. Host cache state was uncontrolled.

The Arch bootstrap was the pinned `2026.12.01` archive. `vm/fetch-arch-bootstrap.sh` checked SHA-256 `9aae9261f3cbbbec396f73ca0173834f0f451e33679ad753f1a80a0dec7eeb0c` and the configured Arch signing key; the provisioning serial trace is retained in `raw/`.

## Results

Thirty alternating pairs completed with zero failed boots. The matched console workload required mounts, hostname, loopback, three supervised Unix socket workers, and a serial getty.

| Metric | Rynit median | systemd median | Paired Rynit minus systemd (95% median-rank interval) |
|---|---:|---:|---:|
| Manager to workload ready (ms) | 6.196 | 169.353 | −163.195 [−165.437, −161.909] |
| Serial login ready (ms) | 2,204.009 | 2,359.729 | −157.812 [−165.633, −148.106] |
| PID 1 PSS (KiB) | 1,631 | 13,859.5 | −12,220.5 [−12,242, −12,202] |

All pairs favored Rynit on both measured markers. This remains a comparison of one Artix/Arch fixture and does not establish universal performance or cover desktop readiness, shutdown, or gaming. P99 is omitted because 30 samples are insufficient under the project's quantile policy.

All per-attempt JSON, serial/diagnostic logs, paired summary, image/kernel/initramfs hashes, systemd provisioning trace, and input hashes are retained. SHA-256 checks cover each JSON, serial, and diagnostics file. The Arch root disk remains temporary; the pinned bootstrap and provisioning script can recreate it. Package build output and full source hashes are retained in the linked [current-source Artix runit report](../matched-runit-current-source-r1/README.md).

Recreate the Arch root and rerun:

```sh
RYNIT_LAB_STATE=vm/state python3 vm/lab.py prepare-systemd \
  --base vm/state/artix-current-runit-v54.qcow2 \
  --output vm/state/arch-current-systemd-v54.qcow2

RYNIT_LAB_STATE=vm/state RYNIT_BENCHMARK_RUNS=benchmarks/runs \
python3 benchmarks/compare.py \
  --image vm/state/arch-current-systemd-v54.qcow2 \
  --against systemd --pairs 30 --timeout 45
```
