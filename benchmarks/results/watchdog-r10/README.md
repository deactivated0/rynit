# Watchdog verification on Artix KVM

The packaged `rynit 0.1.0-10` guest passed a watchdog expiry and recovery test. A notifying service stopped sending heartbeats after readiness. Rynit killed its main process, reported `watchdog timed out`, stopped its dependent service and kept the default target active. A second service intentionally missed its first watchdog deadline, restarted once and sent heartbeats for more than two watchdog intervals. The test confirmed its replacement PID remained active and stopped cleanly. The same boot completed the existing crash, timeout, IPC and shutdown smoke checks. Smoke trace · Machine-readable result

The VM used a linked QCOW2 image with disposable boot writes. Its Dinit recovery entry reached its marker and serial login. Guest deployment · Dinit recovery

```sh
vm/lab.py --timeout 75 test smoke --image vm/state/artix.watchdog.verified.qcow2
vm/lab.py --timeout 65 test dinit --image vm/state/artix.watchdog.verified.qcow2
```
