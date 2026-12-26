# Timer activation handoff v8: Artix KVM validation

## Scope

Version 8 adds live timer activation state to the bounded handoff envelope and assigns timerfds a distinct descriptor-manifest role. Debug manager audits round-trip the timer state during service-manager events and validate its source/unit ownership. This is capture and codec validation only: the timerfd is not transferred or restored, and `rynctl daemon-reexec` remains unimplemented.

## Guest validation

The Artix guest rebuilt and installed the `rynit`, `rynit-services`, and `rynit-tools` packages at `pkgrel=58`. The core package check passed **124** tests, manager integration passed **36**, the `rynctl` suite passed **7**, and the remaining utility/completion checks passed. Service-graph verification reported **123 units and 94 ordering edges**. PID 1 was built with debug manager audits enabled.

The installed image passed the Artix `activation` KVM scenario, which exercises recurring timer start/cancel behavior, persistent calendar catch-up, wall-clock jumps, fractional calendar deadlines, last-day calendar rules, and path-watch reattachment/glob behavior. It reached `activation-lab.target` with manager initialization at **12 ms** and target readiness at **231 ms**, then powered off cleanly with root read-only, zero managed mounts, and no forced shutdown. The serial log contains each timer/path assertion and `RYNIT_ACTIVATION_TEST_COMPLETE`; no manager handoff audit failure was logged.

The same guest image booted into the preserved Dinit recovery environment and reached `DINIT_RECOVERY_READY` plus the serial login prompt (success at **4.24 s**, login at **5.26 s**). The new QCOW2 layer passed `qemu-img check` with no errors. The original Artix base image SHA-256 remains `1bfdef5f159ac78a3bec9d8d5442199bfb738665ce7936254ec67f7d1a627c2e`.

The test layer is retained temporarily at `/tmp/rynit-lab-state/artix-timer-v8-r1.qcow2`; it is backed by the validated v7 layer in the same temporary directory, which in turn is backed by the unchanged Artix base. The chain does not fit in the 2.7 GiB free on Games2, so it remains under `/tmp`. Guest packages, serial logs, reports, image hashes, and source hashes are retained in this workspace report and `packaging/artifacts/2026-12-14-timer-v8`.

These are correctness and recovery checks, not boot-performance comparisons. No desktop, GPU, or gaming benchmark was run.

## Reproduction

```sh
PYTHONPATH=vm RYNIT_LAB_STATE=/tmp/rynit-lab-state \
  CARGO_TARGET_DIR=/tmp/rynit-dev-target \
  python3 vm/lab.py deploy --build-in-guest --debug-manager-audit --linked \
  --base /tmp/rynit-lab-state/artix-handoff-v7-automount-r1.qcow2 \
  --output /tmp/rynit-lab-state/artix-timer-v8-r1.qcow2
PYTHONPATH=vm RYNIT_LAB_STATE=/tmp/rynit-lab-state \
  CARGO_TARGET_DIR=/tmp/rynit-dev-target \
  python3 vm/lab.py test activation \
  --image /tmp/rynit-lab-state/artix-timer-v8-r1.qcow2
PYTHONPATH=vm RYNIT_LAB_STATE=/tmp/rynit-lab-state \
  CARGO_TARGET_DIR=/tmp/rynit-dev-target \
  python3 vm/lab.py test dinit \
  --image /tmp/rynit-lab-state/artix-timer-v8-r1.qcow2
```

See `SHA256SUMS` and `raw/` for exact package/source/image hashes, serial output, and machine-readable results. Fuzz evidence is recorded separately in [the v8 fuzz report](../reexec-timer-activation-v8-fuzz-r1/README.md).
