# Active swapfile across PID 1 re-exec

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

**Result: passed in four independent Artix KVM boots.** Each disposable overlay created a protected 32 MiB swapfile on the guest's ext4 root, activated its native Rynit `.swap` unit, then re-executed PID 1 while the swapfile and test service were active. All four runs retained the swapfile identity and active kernel swap entry, passed a post-handoff 16 MiB pageout/readback, and shut down cleanly.

## Checks performed

The fixture creates `/var/lib/rynit/reexec-swapfile` as a root-owned mode-0600 file, formats it with `mkswap`, and configures priority 90. Before re-exec, the test records PID 1 and service start times, service PID/restart count, file device/inode/owner/mode/size, and `/proc/swaps` size/priority. After `rynctl daemon-reexec`, it requires PID 1, the service, target, restart count, file metadata, and active swap entry to remain stable. A 16 MiB anonymous-memory pageout is then read back and verified. The harness requires one exact identity marker, a positive swapped-page count, and one pageout-success marker.

## Results

| Check | Result |
|---|---:|
| PID 1 and service identity preserved | 4/4 boots |
| Target active; service restart count unchanged | 4/4 boots |
| Swapfile inode/metadata and active swap size/priority preserved | 4/4 boots |
| Post-handoff pageout/readback | 16,384 KiB swapped; 16,777,216 bytes verified in each boot |
| Managed swap remaining after shutdown | 0 in all boots |
| Rynit init / target-ready observations | 988/1,970 ms; 1,088/1,989 ms; 1,021/1,852 ms; 926/1,750 ms |
| Shutdown | All unforced; root read-only; zero managed mounts; QEMU status 0 |
| Host VM-harness tests | 93 passed |

These timings are functional-run observations, not boot benchmarks. They do not compare Rynit against another supervisor.

The same unchanged base image reached Dinit recovery login at 12,653 ms in a separate boot. Each swapfile test used a disposable overlay, so the base image remained unchanged. See the Dinit recovery JSON and serial evidence and base image.

## Setup and scope

The guest used the saved Artix x86_64 `0.1.0-66` package image on QEMU/KVM with host CPU, 4 vCPUs, 4 GiB RAM, VirtIO storage/network, `cache=none`, and serial-only output. All overlays and logs were on `$RYNIT_WORKSPACE/vm/state`. No host init, bootloader, or essential configuration was changed. No GPU device, passthrough, graphics test, or game test was used.

This closes the swapfile re-exec check for a root-owned file on the guest ext4 root. Additional device-mapper layouts, broader desktop-service combinations, and autofs worker-state refusal remain on the [release roadmap](../../../docs/roadmap.md).

## Artifacts

- Test image: `artix-r66-handoff-negative-r2.qcow2`
- Run 1: setup JSON · setup serial · test JSON · test serial
- Runs 2–4: run 2 · run 3 · run 4. Each report's sibling `.serial` file contains the full trace; setup JSON/serial are retained in the same directory.
- Host tests: `reexec-storage-vm-harness-tests-20261218.txt`
- Test source: [`guest-swapfile-setup.sh`](../../../vm/guest-swapfile-setup.sh) · [`guest-swapfile-test.sh`](../../../vm/guest-swapfile-test.sh) · `guest-zram-pageout.c` · [`vm/lab.py`](../../../vm/lab.py) · [`vm/test_lab.py`](../../../vm/test_lab.py)
- Package archives and text evidence checksums (QCOW2 excluded): `SHA256SUMS`. Verify from repository root with `sha256sum -c benchmarks/results/reexec-swapfile-artix-r1/SHA256SUMS`.
