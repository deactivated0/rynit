# Cgroup task-limit verification on Artix KVM

The packaged `rynit 0.1.0-11` guest exercised an eight-task service limit. A fixture created seven threads and observed `EAGAIN` on another creation attempt. The guest checked `pids.current`, `pids.max` and `pids.events`, started and stopped a separate service while the limit was reached, then stopped the fixture and verified its cgroup was removed. Smoke trace

The suite also populated a service cgroup before attempting to start the matching unit. Rynit rejected the start, left its existing limit at 64 tasks, and left the occupant alive. This checks the ordering of the population check and the limit write. Watchdog and shutdown checks also passed. Smoke trace · Result

The package was built inside Artix. Native fstab and the Dinit recovery entry passed on the package image. The final fixture image used a linked QCOW2 overlay and disposable writes. Package build · Fstab check · Fixture deployment · Dinit recovery

```sh
vm/lab.py --timeout 80 test smoke --image vm/state/artix.tasklimit.verified.qcow2
vm/lab.py --timeout 65 test dinit --image vm/state/artix.tasklimit.verified.qcow2
```
