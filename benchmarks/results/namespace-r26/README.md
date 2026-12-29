# Private service mounts in Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The r26 Artix package uses the compiled graph to launch services with private
mounts. The guest tests cover mounted and nested directories, temporary
filesystems, working directories and mount propagation. The smoke suite,
Dinit recovery, native mount units, and seccomp regression tests passed.
[Configuration guide](../../../docs/service-mounts.md) · Namespace test · Smoke · Dinit recovery · Mount regression · Seccomp regression

A parallel integration run exposed a directory-name collision in the test
fixture. The fixture now includes a per-process sequence number and creates
the directory with private permissions. The full workspace suite and five
additional manager integration runs passed. Failed test trace · Workspace test results

| Guest case | Verified result |
| --- | --- |
| `PrivateMounts=yes` | A mount created by the service was visible to its executed child. The manager and other services retained their original views, and a mount created later by the manager stayed outside the isolated service. |
| `PrivateTmp=yes` | Two services using UID 65200 had separate writable `/tmp` and `/var/tmp` instances. The host-visible guest temporary files stayed outside those views. |
| `ReadOnlyPaths=` | A root service with an empty capability bound and a service running as UID 65200 read existing content and received `EROFS` for writes into an ordinary directory and its nested tmpfs. |
| `WorkingDirectory=` | A relative write from a root service's protected working directory was denied. A service using a private `/tmp` created its temporary file in the private namespace. |
| Invalid launch | A symlink, a writable mount-path ancestor, and a working directory outside the service UID's permissions failed before exec. Their service cgroups were removed. |

On the first test, the negative mount-lookup check called `findmnt` for an
absent target. Its exit status tripped the fixture's inherited error trap.
The retry matched the exact path in `/proc/self/mountinfo`, verified both
directions, and powered off with the root filesystem read-only and no managed
mounts remaining. Initial trace

```sh
vm/lab.py --timeout 90 deploy --build-in-guest --linked \
  --base vm/state/artix.topology-r25.qcow2 --output vm/state/artix.namespace-r26.qcow2
vm/lab.py test smoke --image vm/state/artix.namespace-r26.qcow2
vm/lab.py test dinit --image vm/state/artix.namespace-r26.qcow2
vm/lab.py test mount --image vm/state/artix.namespace-r26.qcow2
vm/lab.py test seccomp --image vm/state/artix.namespace-r26.qcow2
```

## Default boot path

All 30 paired console boots completed on the same Artix image, kernel,
initramfs and workload. Neither build used service mount restrictions or the
compiled graph. The runner alternated order. Its `candidate` is staged r25
and its `reference` is installed r26. The table reports r26 minus r25. Host
caches and background activity were uncontrolled. The packaged manager ELF
grew from 1,070,056 to 1,086,440 bytes. All samples · Full statistics · [Distribution](boot-regression/distribution.svg) · Image and kernel hashes · Executable hashes

| Metric | r25 median | r26 median | Median paired difference | 95% median rank interval |
| --- | ---: | ---: | ---: | ---: |
| Manager handoff to workload readiness | 38.30 ms | 37.78 ms | −1.43 ms | −3.91 to +3.47 ms |
| QEMU launch to serial login | 2,407.58 ms | 2,402.42 ms | −8.56 ms | −35.34 to +1.83 ms |
| PID 1 RSS | 2,994 KiB | 3,050 KiB | +20 KiB | +16 to +56 KiB |
| PID 1 PSS | 1,568.5 KiB | 1,637.5 KiB | +20 KiB | +16 to +57 KiB |
| PID 1 read calls at readiness | 2,280 | 2,279 | 0 | −1 to 0 |

Both timing intervals cross zero. This workload measured console readiness
and its PID 1 memory remained above the project targets.

```sh
vm/lab.py --timeout 90 deploy --refresh-fixtures --compare-guest --linked \
  --base vm/state/artix.namespace-r26.qcow2 --output vm/state/artix.compare-namespace-r26.qcow2 \
  --compare-candidate vm/state/packages/artix.topology-r25/rynit-0.1.0-25-x86_64.pkg.tar.zst
python3 benchmarks/compare.py --builds --pairs 30 --image vm/state/artix.compare-namespace-r26.qcow2
```

## Configured service launch latency

A separate guest test ran `/usr/bin/true` as UID and GID 65200 in two
oneshot services. One service used `PrivateTmp=yes` and
`ReadOnlyPaths=/usr /etc`. The other used the shared mount view. After one
warmup pair, the fixture alternated order for 30 pairs and timed each
blocking start request through completion. This measurement includes the
control socket round trip. Stop requests and serial output were outside the
measured interval. All launch samples and statistics · Measured guest trace

| Measurement | Median |
| --- | ---: |
| Plain oneshot completion | 584 μs |
| Isolated oneshot completion | 698 μs |
| Paired increase with isolation | 113 μs |
| 95% median rank interval for the increase | 63 to 128 μs |

The final guest test also confirmed the private tmpfs size, inode limits and
mount flags. The first timing attempt lost the end of its serial stream to
poweroff. The fixture now drains the console before requesting poweroff. Its
retry captured all 30 pairs and the completion marker. The versioned graph
reader also passed the fresh, stale and corrupt cache regression boots with
native fstab. Incomplete timing trace · Compiled graph regression · Stale graph regression · Corrupt graph regression

```sh
vm/lab.py --timeout 90 deploy --refresh-fixtures --linked \
  --base vm/state/artix.namespace-r26.qcow2 --output vm/state/artix.namespace-latency-r26.qcow2
vm/lab.py test namespace --image vm/state/artix.namespace-latency-r26.qcow2
vm/lab.py test graph --image vm/state/artix.namespace-r26.qcow2
python3 benchmarks/namespace_latency.py vm/state/artix.namespace-latency-r26-namespace-test.serial
```
