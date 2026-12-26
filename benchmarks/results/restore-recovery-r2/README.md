# Artix PID 1 recovery

Five disposable boots passed on the test build with owned recovery descriptors. After injected startup failure, PID 1 retained start time 8 and service PID 218 retained start time 149 (kernel ticks). The post-recovery log appeared once. Failed exec, ordinary re-execution and smoke also passed. All four Rynit tests shut down without force with read-only root and zero managed mounts. Dinit reached recovery login. The package installation guest separately reported a busy root and synchronized it writable.

The packages include VM fault injection. Use only in the lab. From the repository root run

```sh
vm/lab.py deploy --linked --vm-reexec-test --install-packages benchmarks/results/restore-recovery-r2/packages --output vm/state/artix.recovery-replay.qcow2
python3 vm/verify-reexec-recovery.py vm/state/artix.recovery-replay.qcow2 replay-results
```

The original run used a refreshed Artix base. Replaying on a different base can change kernel and package versions. See [limitations](../../../docs/reexec.md). The earlier run predates the ownership change.
