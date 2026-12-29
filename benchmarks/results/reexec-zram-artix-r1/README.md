# Active ZRAM swap across PID 1 re-exec

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

**Result: passed in five independent Artix KVM boots.** Each disposable overlay exercised the production `daemon-reexec` path with active `zram0.swap`. PID 1, the test service, target, restart count, `/dev/zram0`, and the active swap entry remained unchanged; post-handoff 16 MiB pageout/readback succeeded. All five guests stopped managed swap cleanly. The fifth run revalidated the shared pageout helper after it gained a swapfile label argument; the ZRAM default label remained intact. The same image separately booted through Dinit recovery to serial login.

## Checks performed

The test starts the packaged `zram0.swap` unit (`ZramSize=256M`, priority 100), then records PID 1 and test-service start times, the service main PID/restart count, the block-device major/minor, the ZRAM sysfs path and capacity, the active `/proc/swaps` size/priority, and active target/service state. It requests `rynctl daemon-reexec` while both the `Console=yes` test service and managed ZRAM swap are active. After re-exec it requires those process identities and active states to match, verifies the restart count is unchanged, confirms the swap unit remains active with the same swap size/priority and configured capacity, and writes/pages out/reads back 16 MiB. The harness requires exactly one identity marker and one successful post-handoff pageout marker.

## Results

| Check | Result |
|---|---:|
| PID 1 start time preserved | 5/5 boots |
| Test service PID and start time preserved | 5/5 boots |
| ZRAM device major/minor and sysfs identity preserved | 5/5 boots |
| Managed `zram0.swap` active before and after handoff | 5/5 boots |
| Test target active; restart count unchanged | 5/5 boots |
| Post-handoff pageout/readback | 16,384 KiB swapped; 16,777,216 bytes verified in each boot |
| Managed swap remaining after shutdown | 0 in all boots |
| Rynit init / target-ready observations | 1,167/2,069 ms; 603/1,420 ms; 834/1,772 ms; 1,107/2,146 ms; 909/1,875 ms |
| Rynit shutdown | All unforced; root read-only; zero managed mounts; QEMU status 0 |
| Dinit recovery | Serial login at 12,653 ms; QEMU status 0 |
| VM harness | 93 tests passed |

The timing values are functional-run observations, not boot benchmarks. Five runs improve repeatability for this ZRAM configuration; they do not cover other storage layouts.

The first attempt stopped at a test assertion that assumed `/proc/swaps` would report exactly 262,144 KiB for a configured 256 MiB device. The kernel reports a page-adjusted size. The final check accepts the positive active size and priority 100, still checks the exact 256 MiB sysfs capacity, and requires the `/proc/swaps` size/priority pair to remain unchanged across re-exec. A later guest completed successfully but the host harness rejected its pageout marker because the login prompt shared that serial line. The parser now accepts this prompt-prefixed marker and has regression tests; the original trace is retained. The final five successful run traces are retained.

## VM setup and scope

The test used the saved Artix x86_64 `0.1.0-66` image on QEMU/KVM with host CPU, 4 vCPUs, 4 GiB RAM, VirtIO storage/network, `cache=none`, and serial-only output. The test overlay and scratch seed were created under `$RYNIT_WORKSPACE/vm/state`. No host boot configuration or init was changed. No GPU device, passthrough, graphics test, or game test was used.

This verifies repeated active ZRAM swap handoff for this guest kernel and unit configuration. It does not cover swapfile handoff, additional device-mapper layouts, or autofs worker-state behavior; those remain on the [release roadmap](../../../docs/roadmap.md).

## Artifacts

- Test image: `artix-r66-handoff-negative-r2.qcow2`
- Successful ZRAM run: JSON · serial trace
- Independent repeats: run 2 JSON · serial; run 3 JSON · serial; run 4 JSON · serial
- Shared-helper revalidation: JSON · serial trace
- Same-line parser regression trace: `artix-r66-handoff-negative-r2-zram-same-line-parser-failure.serial`
- ZRAM fixture setup: JSON · serial trace
- Dinit recovery: JSON · serial trace
- Host VM-harness tests: `reexec-storage-vm-harness-tests-20261218.txt`
- Test implementation: [`guest-zram-test.sh`](../../../vm/guest-zram-test.sh) · [`guest-zram-setup.sh`](../../../vm/guest-zram-setup.sh) · `guest-zram-pageout.c` · [`vm/lab.py`](../../../vm/lab.py) · [`vm/test_lab.py`](../../../vm/test_lab.py)
- Checksums for package archives and text evidence (QCOW2 image excluded): `SHA256SUMS`. Verify from the repository root with `sha256sum -c benchmarks/results/reexec-zram-artix-r1/SHA256SUMS`.
