# Readiness and watchdog compatibility in Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Rynit r29 and `rynit-compat` 0.1.0-3 ran the guest fixture through the
`sd_notify` and `sd_watchdog_enabled` functions exported by Artix
libelogind 257.16-1. The foreground fixture ran as UID 65534 and retained
the PID reported by Rynit.
Package build · Package export · Package hashes · Setup · Guest test

| Case | Guest result |
| --- | --- |
| Readiness authentication | A second process under the same UID could send a datagram without advancing readiness. An oversized datagram and a malformed readiness assignment also left the unit starting until its deadline. |
| Readiness lifecycle | A valid datagram released readiness. The relay left the service cgroup and the daemon had no extra child to reap. The service reached readiness again after SIGKILL and a restart. |
| Watchdog | The guest library reported the configured 600 ms interval. The service remained active through several intervals while the main process sent keep-alives. It failed with a watchdog timeout after the main process paused even though another process continued trying to send keep-alives. The cgroup drained. |
| Combined adapters | The same foreground process used libelogind to consume named Unix, TCP and UDP listeners and report readiness. It served all three transports. |
| Migration | The packaged migrator staged a systemd `Type=notify` unit, reported its adapter requirement, and the staged definition started under Rynit after a reload. |
| Shutdown | The guest reported zero managed mounts, read-only root and normal kernel poweroff. |

The active watchdog relay measured **473 KiB PSS** in one guest snapshot
after several heartbeats. Its stripped executable was 431,128 bytes. The
readiness-only adapter left no relay running after notifying PID 1.
Guest trace

The native readiness and watchdog smoke test, Artix udev and D-Bus test,
elogind and PAM session test, standalone socket compatibility test, and
Dinit recovery boot also passed.
Smoke · Artix foundation · Artix session · Socket regression · Dinit

The first guest run copied an old fixture from the default Cargo target
directory after compiling the new one into a custom directory. The lab now
uses the same target directory for compilation and staging. A fixture-only
retest passed before the final packages and fixture were rebuilt and tested
together. Initial diagnostic trace · Fixture-only retest

```sh
CARGO_TARGET_DIR=/tmp/rynit-r29-build vm/lab.py --timeout 90 deploy \
  --build-in-guest --with-extras all --linked \
  --base vm/state/artix.sdlisten-compat-r2.qcow2 --output vm/state/artix.sdnotify-final-r29.qcow2
vm/lab.py --timeout 45 test sdnotify --image vm/state/artix.sdnotify-final-r29.qcow2
```

## Default console boot

All 30 pairs booted the same Artix console workload on a shared image and
kernel. The services used native activation and the optional relay was
inactive. Each pair alternated order. The runner labels the staged r28
manager `candidate` and the installed r29 manager `reference`. The table
reports r29 minus r28. The packaged manager remained 1,115,112 bytes.
Host caches and background load were uncontrolled. One r28 run reached the
login prompt in 3,727.98 ms and remains in the trace and summary.
Configuration · Executable hashes · All samples · Full statistics · [SVG distribution](boot-regression/distribution.svg)

| Metric | r28 median | r29 median | Median paired difference | 95% median rank interval |
| --- | ---: | ---: | ---: | ---: |
| Manager entry to service readiness | 38.86 ms | 39.06 ms | −1.02 ms | −6.81 to +6.81 ms |
| QEMU launch to serial login | 2,348.83 ms | 2,353.07 ms | +0.49 ms | −7.01 to +7.19 ms |
| PID 1 RSS | 3,036 KiB | 3,036 KiB | 0 KiB | −4 to +48 KiB |
| PID 1 PSS | 1,609 KiB | 1,609 KiB | +1.5 KiB | −4 to +9 KiB |
| PID 1 reads at readiness | 2,279 | 2,280 | 0 | 0 to +1 |

The intervals cross zero for both readiness measurements. Both builds used
one supervisor on this workload. The 30 samples support P95 reporting.

```sh
CARGO_TARGET_DIR=/tmp/rynit-r29-build vm/lab.py --timeout 90 deploy \
  --refresh-fixtures --compare-guest --linked \
  --base vm/state/artix.sdnotify-final-r29.qcow2 --output vm/state/artix.compare-sdnotify-r29.qcow2 \
  --compare-candidate vm/state/packages/artix.luks-r28/rynit-0.1.0-28-x86_64.pkg.tar.zst
python3 benchmarks/compare.py --builds --pairs 30 --image vm/state/artix.compare-sdnotify-r29.qcow2
```
