# Shutdown signal handling in Artix KVM

Three independent Artix smoke boots exercised an additional signal during shutdown. A test target starts a foreground service and a trigger. The trigger sends `SIGTERM` to PID 1, starting a poweroff. While the foreground service runs its `ExecStopPost=`, the hook sends `SIGINT` to PID 1, then queries `rynctl is-system-running`. In all three runs the manager remained responsive and reported `stopping`; the VM powered off rather than changing the accepted action to reboot. Each serial trace contains `RYNIT_SHUTDOWN_SECOND_SIGNAL_HANDLED` followed by `RYNIT_SHUTDOWN_SYNCED forced=false root_read_only=true managed_mounts_remaining=0`.

The same fixture-updated image booted into Dinit recovery and reached `DINIT_RECOVERY_READY`. `qemu-img check` reported no image errors. The linked overlay is 4.45 MiB with SHA-256 `6d3bc1c5d7da099f7fdba0f5e7d370c6d09e5f965252164bb82b458818563dbe`; its backing chain is retained in `$RYNIT_STORAGE`.

```sh
python vm/lab.py deploy --refresh-fixtures --linked \
  --base vm/state/artix.orphan-reaper-r115.qcow2 \
  --output vm/state/artix.shutdown-interrupt-r116.qcow2
python vm/lab.py --timeout 120 test smoke \
  --image vm/state/artix.shutdown-interrupt-r116.qcow2
python vm/lab.py --timeout 65 test dinit \
  --image vm/state/artix.shutdown-interrupt-r116.qcow2
```

Raw logs: first smoke run · second smoke run · third smoke run · Dinit recovery.
