# Concurrent service PID 1 re-execution: Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

## Result

Three independent snapshot boots of the feature-gated Artix guest passed `rynctl daemon-reexec` with two active foreground services at the same time: one `Type=exec` service and one `Type=simple` service. In every run, PID 1 and both services retained their process identities. Both signal-triggered service log markers appeared exactly once after the new manager restored its log readers.

| Check | Observed result |
| --- | --- |
| PID 1 start time | Unchanged in all three runs (10, 11, 10) |
| `Type=exec` PID / start time | 219 / 118, 220 / 119, 222 / 132; unchanged across each re-exec |
| `Type=simple` PID / start time | 218 / 118, 219 / 119, 221 / 132; unchanged across each re-exec |
| Post-re-exec markers read by `rynlog` | Exactly one per service in all three runs |
| Manager initialization | 17 ms, 13 ms, 12 ms |
| Target readiness | 52 ms, 70 ms, 18 ms |
| Shutdown | Non-forced in all runs; root read-only; zero managed mounts |
| Re-exec QEMU status | 0 in all three runs |
| Dinit recovery marker / serial login | Passed / 5,119.7 ms |
| Dinit recovery QEMU status | 0 |

This is functional re-execution evidence from three test boots with two service process/log-reader entries active together. It does not establish general service-set continuity or a boot-time advantage. Notification services, socket activation, path and timer watches, storage workers, more concurrent services, and recovery after the replacement image has successfully started remain unverified. The 52 ms value is readiness for this dedicated test target, not a desktop boot benchmark. Dinit's login timing is a recovery check, not a timing comparison.

## Configuration and limits

- Artix Linux x86_64 guest under QEMU/KVM, 4 vCPUs, 4096 MiB RAM, VirtIO disk/network, serial console, snapshot test boots, and `cache=none`.
- The `vm-reexec-test` feature and `reexec-multi.target` are test-only. The normal package build excludes the VM test client and test units.
- The installed guest package set is `0.1.0-58`; the test-only package archives and their hashes are preserved here.
- Raw deploy, export, three re-exec JSON/serial runs, and Dinit JSON/serial evidence is in `raw/`. `SHA256SUMS` verifies those files; `SOURCE_SHA256SUMS` identifies the source inputs.
- The 798 MiB allocated test QCOW2 and its backing chain stayed in volatile `/tmp`. They were not copied to Games2 because that filesystem had only 893 MiB free. Recreate the disposable image from the Artix/Dinit base and the feature-gated deploy command below if the scratch image is gone.
- `cargo test --locked --workspace --features rynit/vm-reexec-test`, strict feature Clippy, `cargo fmt --check`, shell syntax checks, and all 49 `vm/test_lab.py` tests passed.
- No GPU test, GPU passthrough, physical host boot, or physical deployment was performed.

## Reproduction

With the preceding re-exec test image chain present in `/tmp/rynit-lab-state`, build/install the feature-gated package set inside the Artix guest:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-state \
CARGO_TARGET_DIR=/tmp/rynit-reexec-multi-target \
PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 1800 deploy \
  --build-in-guest --vm-reexec-test --linked \
  --base /tmp/rynit-lab-state/artix-reexec-live-r2.qcow2 \
  --output /tmp/rynit-lab-state/artix-reexec-multi-r1.qcow2
```

Run the two-service handoff and then Dinit recovery:

```sh
RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 240 \
  test reexec-multi --image /tmp/rynit-lab-state/artix-reexec-multi-r1.qcow2

RYNIT_LAB_STATE=/tmp/rynit-lab-state PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=vm \
  python3 vm/lab.py --memory 4096 --cpus 4 --timeout 240 \
  test dinit --image /tmp/rynit-lab-state/artix-reexec-multi-r1.qcow2
```
