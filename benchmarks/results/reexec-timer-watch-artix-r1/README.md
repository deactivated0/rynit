# Artix live timer-watch re-execution

## Scope

This functional QEMU/KVM test extends the supported PID 1 re-execution subset with one stable, active timer unit. The timer's timerfd must survive `execve` with its original deadline; its service must still activate once after that deadline. This is not a boot-speed benchmark or proof of general activation support.

## Result

On 2026-12-14, the feature-gated Rynit package booted Artix x86_64 under QEMU/KVM with 4 vCPUs, 4 GiB RAM, host CPU exposure, and VirtIO storage/network. The re-exec test used `reexec-notify.target`, including concurrent `Type=exec`, `Type=simple`, `Type=notify` with a two-second watchdog, a settled `Type=forking` daemon, and `reexec-live-timer.timer` (`OnActiveSec=4s`).

The timer reported 3,842 ms remaining before re-exec and 3,811 ms after a 30 ms handoff. It then activated its service, which created the expected one-shot marker. PID 1 retained start time 9; the `exec`, `simple`, `notify`, and `forking` services retained their PIDs and `/proc` start times. The notification arrived once, and the original watchdog deadline expired. The guest shut down without force, left the root read-only with zero managed mounts, and QEMU exited 0. The one-run target readiness was 87 ms; this is a functional test observation, not a performance sample.

The same linked image booted its Dinit recovery entry to serial login at 5,077 ms and exited QEMU with status 0. That timing includes GRUB selection and is not comparable to the Rynit test boot.

## Verification

- `cargo fmt --all -- --check`: passed.
- `cargo test --locked --workspace --all-targets --features rynit/vm-reexec-test`: passed.
- `cargo clippy --locked --workspace --all-targets --features rynit/vm-reexec-test -- -D warnings`: passed.
- `PYTHONPATH=vm PYTHONDONTWRITEBYTECODE=1 python -m unittest -q test_lab`: 53 tests passed.
- Python compile and shell syntax checks: passed.
- Artix `reexec-notify` and Dinit recovery QEMU tests: passed, both with QEMU status 0.

After the QEMU run, three additional host tests exercised `CLOCK_BOOTTIME` and `CLOCK_REALTIME` timerfd restoration, retained persistent stamps, and rejected a changed stamp and a mismatched timerfd deadline. The complete current-source workspace suite then passed with 148 Rynit core tests; the QEMU result above still covers the monotonic timer case only.

## Limits

The runtime restore covers a stable timerfd-backed timer watch; this QEMU case exercises one monotonic `OnActiveSec` timer. Calendar-clock changes, persistent timer restoration, sockets, paths, automounts, mounted storage, full desktop service sets, and rollback after the replacement image has started remain unverified. This result establishes no competitive boot-time claim. No GPU test or GPU passthrough was performed.

## Reproduction

The VM image is a disposable linked QCOW2 chain under `/tmp/rynit-lab-state`; the Dinit-bearing base remains unchanged. Test-feature package archives are saved in `packaging/artifacts/2026-12-14-reexec-timer-watch-r1`.

From the repository root:

```bash
mkdir -p /tmp/rynit-lab-state
export RYNIT_LAB_STATE=/tmp/rynit-lab-state
python vm/lab.py --timeout 60 test reexec-notify \
  --image /tmp/rynit-lab-state/artix.reexec-timer-r6.qcow2
python vm/lab.py --timeout 60 test dinit \
  --image /tmp/rynit-lab-state/artix.reexec-timer-r6.qcow2
```

Raw serial logs and the JSON test summaries are in `raw/`. The QCOW2 test image is intentionally not copied into the repository.
