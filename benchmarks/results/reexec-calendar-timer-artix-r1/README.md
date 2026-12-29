# Persistent calendar timer across PID 1 re-exec

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Two final Artix Linux x86_64 QEMU/KVM runs verified a persistent `OnCalendar=` timer across successful same-PID Rynit re-execution. Both used the saved Rynit `0.1.0-58` test packages, 4 vCPUs, 4 GiB RAM, host CPU passthrough, and VirtIO storage and networking. The timer fires every five seconds at 250 ms and uses `Persistent=yes`.

The active `Type=exec` client waited for a stable persistent stamp and an unexpired deadline more than 1.5 seconds away, requested `rynctl daemon-reexec`, then verified that the deadline and stamp remained valid through restore. The restored timer fired once afterward and advanced the stamp. The harness accepts up to 150 ms of deadline observation variance. Both runs passed that check, preserved the active timer and client, and shut down with a read-only root, no managed mounts, and QEMU status 0.

## Results

| Run | PID 1 init | Target ready | Deadline before | Deadline after | Handoff | Stamp advanced after firing | Shutdown |
| --- | ---: | ---: | ---: | ---: | ---: | --- | --- |
| Saved image run 1 | 78 ms | 120 ms | 4,549 ms | 4,523 ms | 13 ms | Yes | Clean, read-only root, 0 managed mounts, QEMU 0 |
| Saved image run 2 | 294 ms | 723 ms | 4,626 ms | 4,491 ms | 98 ms | Yes | Clean, read-only root, 0 managed mounts, QEMU 0 |

These timings describe two functional test boots, not a boot performance benchmark. A separate Dinit recovery boot on the same r3-linked image reached the serial login prompt at 8,972 ms; QEMU exited 0.

The final test image is artix.reexec-calendar-r3.qcow2, a 4.2 MiB linked QCOW2 layer backed by the existing `artix.rynit.qcow2`. Its allocated size is about 3.1 MiB. It retains the Dinit recovery entry. The image SHA-256 is recorded in `image.SHA256SUMS`; `qemu-img check` passed for the saved layer.

## Earlier failed attempts

The first saved-image attempts used a one-second timer period. One did not meet the deadline check; another observed the timer occurrence or persistent stamp change during the handoff. Both guest-level failures shut down cleanly and are retained in `raw/saved-layer-failed.serial` and `raw/saved-layer-short-period-failed.serial`. The test cadence was lengthened to five seconds before the two passing final runs. These are test failures, not unexplained VM crashes or power-loss events.

## Reproduction

The image was deployed from the saved Artix packages using `vm/lab.py deploy --install-packages ... --linked`, then validated with:

```sh
python3 vm/lab.py --timeout 45 test reexec-calendar --image vm/state/artix.reexec-calendar-r3.qcow2
python3 vm/lab.py --timeout 45 test dinit --image vm/state/artix.reexec-calendar-r3.qcow2
```

Raw serial logs and JSON results are in `raw/`; `raw/SHA256SUMS` covers those evidence files. No GPU test or passthrough was run.

## Limits

This validates one persistent realtime calendar timer, one active foreground service, and a timer-triggered one-shot service. It does not establish general re-exec support for socket, path, automount, mounted-storage, active desktop workloads, or rollback after successful image replacement followed by restore failure. No boot-time performance conclusion follows from these readiness values.
