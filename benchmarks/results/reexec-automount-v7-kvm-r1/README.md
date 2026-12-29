# Automount handoff v7: Artix KVM validation

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Scope

Version 7 adds an automount section to the bounded handoff envelope. Each live automount watch records its activation source and unit, any pending autofs request kind and token, and its last retry timestamp. Validation requires the record to match both the activation event FD and the corresponding autofs control FD. Older v5/v6 snapshots remain readable when they contain no unrepresented automount control descriptors; a legacy snapshot with such descriptors is rejected before it could be mistaken for complete state.

This captures state only. It does not transfer descriptors, restore autofs state, or implement `daemon-reexec`.

## Guest validation

The source-built Artix packages were installed in a disposable 12 GiB QCOW2 overlay using KVM, host CPU passthrough, and VirtIO storage/network. The guest package check passed 122 core tests, 36 manager tests, 3 CLI sleep tests, shell completions, and validated 123 units with 94 ordering edges. The build enabled the PID 1 debug manager audit.

The first package check used Cargo's default parallel test scheduling and stalled in the stream socket integration test for more than eight minutes. The same test passed on the host in 0.05 seconds. I made the package check run its full suite serially, rebuilt from the unchanged base, and the full guest check passed. The interrupted run's serial log and JSON are retained as `deploy-parallel-attempt.*`; it is not counted as a package-build pass.

| Scenario | Result |
|---|---|
| Automount target | Passed; manager init 20 ms, target readiness 44 ms |
| Automount shutdown | QEMU status 0; not forced; root read-only; 0 managed mounts |
| Socket activation | Passed; manager init 11 ms, target readiness 198 ms; orderly shutdown |
| Dinit recovery | Reached `DINIT_RECOVERY_READY` and the serial login prompt; QEMU status 0 |
| QCOW2 integrity | `qemu-img check` found no errors |

The overlay SHA-256 is `544fd1a63a4be742f6dba8fa70c84d3ec25ea6e6d5688600da19bf0a22866887`; the unchanged Artix base SHA-256 is `1bfdef5f159ac78a3bec9d8d5442199bfb738665ce7936254ec67f7d1a627c2e`.

The overlay is retained temporarily at `/tmp/rynit-lab-state/artix-handoff-v7-automount-r1.qcow2`. At 2.96 GiB it does not fit in the 2.7 GiB available on Games2, so I left it in `/tmp`; it is not a persistent deliverable. Raw serial logs, JSON results, source hashes, and the three guest-built Artix packages are retained here and under `packaging/artifacts/2026-12-14-automount-v7`.

These are correctness/recovery checks, not boot-performance comparisons. This run did not start a desktop, perform a gaming benchmark, or run any GPU test.

## Reproduction

```sh
PYTHONPATH=vm RYNIT_LAB_STATE=/tmp/rynit-lab-state \
  python3 vm/lab.py deploy --build-in-guest --debug-manager-audit --linked \
  --base vm/state/artix.base.qcow2 \
  --output /tmp/rynit-lab-state/artix-handoff-v7-automount-r2.qcow2
PYTHONPATH=vm RYNIT_LAB_STATE=/tmp/rynit-lab-state \
  python3 vm/lab.py test automount \
  --image /tmp/rynit-lab-state/artix-handoff-v7-automount-r2.qcow2
PYTHONPATH=vm RYNIT_LAB_STATE=/tmp/rynit-lab-state \
  python3 vm/lab.py test socket \
  --image /tmp/rynit-lab-state/artix-handoff-v7-automount-r2.qcow2
PYTHONPATH=vm RYNIT_LAB_STATE=/tmp/rynit-lab-state \
  python3 vm/lab.py test dinit \
  --image /tmp/rynit-lab-state/artix-handoff-v7-automount-r2.qcow2
```

See `SHA256SUMS` for retained artifact checksums and `raw/` for the original serial output and machine-readable reports.
