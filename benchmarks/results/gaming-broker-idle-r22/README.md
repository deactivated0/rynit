# Broker CPU time during a sleeping launch

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

Two linked Artix KVM guests used the same artix.logsafe backing image. Each installed only the optional gaming package over that base. The probe samples the broker's /proc/PID/schedstat during a sleeping launch. Each build has one observation.

| Package | Elapsed ns | Scheduled CPU ns | Scheduling slices |
|---|---:|---:|---:|
| 21 | 1000454006 | 997449080 | 3 |
| 22 | 1000300720 | 0 | 0 |

The old broker subscribed to ordinary readability of cgroup.events and could leave a change pending until launcher exit. Release 22 subscribes to priority events and reads the population state even while the launcher is alive. Both lifecycle runs reached clean shutdown. Dinit login passed on the updated image. The baseline overlapped a guest build. These samples diagnose a busy loop and cannot establish physical game performance or a distribution of idle costs.

Use vm/lab.py deploy --install-optional-packages with each package directory and the same packaged Artix base, then vm/lab.py --timeout 180 test gaming --image IMAGE. The new 1% CPU regression threshold was added after the baseline measurement and is expected to fail on release 21. The probe runs without a renderer.
