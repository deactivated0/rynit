# Active notify-watchdog re-exec on Artix

## Scope

This is a functional QEMU/KVM test of one `Type=notify` service with `WatchdogSec=2s` across PID 1 `execve`. It is not a boot-speed comparison and does not establish general desktop-service continuity.

## Implementation and failures found

The first guest run refused restore because an active watchdog deadline is a future absolute `CLOCK_MONOTONIC` timestamp. The restore path had treated it as a historical lifecycle timestamp. After correcting that conversion, another guest run exposed that lifecycle and scheduler sections sampled the same deadline separately and their serialized nanoseconds did not match exactly. The handoff now restores deadlines against the current monotonic clock and cross-validates the two sections with a 5 ms sampling tolerance. Missing entries and differences above that tolerance remain rejected. Both initial refusals are retained in `raw/`.

## Successful Artix run

The feature-gated Artix guest package build ran the package check successfully: 141 core tests passed, along with package integration targets (36 supervisor tests in the in-guest package check). The VM harness scenario then reported:

- Rynit PID 1 init: 15 ms; target ready: 36 ms. These are measurements from this functional test boot, not benchmark samples.
- PID 1 remained PID 1 with `/proc` start time 12.
- The `Type=exec` and `Type=simple` processes remained PIDs 240 and 239 respectively, each with start time 163.
- The notify process remained PID 238 with start time 163. Its post-re-exec datagram arrived exactly once, and the restored watchdog deadline expired (`notify_watchdog_expired=1`).
- Shutdown was not forced, root was remounted read-only, zero managed mounts remained, and QEMU exited 0.

The same installed test image also booted the preserved Dinit recovery entry to console login in 6,146 ms; QEMU exited 0. This elapsed time includes the GRUB selection path and is not compared with the Rynit functional-test timing.

## Checks

- Host `cargo test --locked --workspace --all-targets --features rynit/vm-reexec-test --target-dir /tmp/rynit-watchdog-target -j 2`: passed, including 141 Rynit core tests.
- Artix guest PKGBUILD check: passed, including the 141 core tests.
- Strict workspace Clippy with `-D warnings`: passed.
- `cargo fmt --all -- --check`, `git diff --check`, shell syntax checks: passed.
- `PYTHONPATH=vm PYTHONDONTWRITEBYTECODE=1 python -m unittest -q test_lab`: all 51 tests passed.
- The feature-gated QEMU `reexec-notify` test and Dinit recovery test both passed with QEMU status 0.
- No GPU test or GPU passthrough was performed.

## Reproduction

The run used 8 GiB RAM, 6 vCPUs, KVM acceleration, host CPU exposure, VirtIO storage/network, and the Artix x86_64 image chain. The disposable output belongs in scratch storage; the QCOW2 was not copied onto Games2. Package archives and raw logs are preserved here and in the package artifact directory.

From the repository root, install the saved package set into a new linked overlay, then run both boot scenarios:

```bash
mkdir -p /tmp/rynit-lab-state
export RYNIT_LAB_STATE=/tmp/rynit-lab-state
python vm/lab.py --memory 8192 --cpus 6 --timeout 1800 deploy \
  --install-packages packaging/artifacts/2026-12-14-reexec-notify-watchdog-r1 \
  --linked --base vm/state/artix.reexec-notify-r1.qcow2 \
  --output /tmp/rynit-lab-state/artix.reexec-notify-watchdog.qcow2
python vm/lab.py --memory 8192 --cpus 6 --timeout 120 test reexec-notify \
  --image /tmp/rynit-lab-state/artix.reexec-notify-watchdog.qcow2
python vm/lab.py --memory 8192 --cpus 6 --timeout 120 test dinit \
  --image /tmp/rynit-lab-state/artix.reexec-notify-watchdog.qcow2
```

The deploy and test helpers write serial and JSON reports to `RYNIT_LAB_STATE`. The test package is feature-gated and should remain isolated to VM validation.
