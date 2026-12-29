# Service capability enforcement in Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The package build and privileged tests run in the disposable Artix lab. The
fixture reads all five kernel capability masks after exec and checks real
ownership changes in a private guest scratch directory. The explicit grants
in the test cover only `CAP_CHOWN`.

A second boot starts PID 1 with `CAP_CHOWN` already absent from its bounding
set. A service that requests the ambient grant must fail before exec. The
fixture checks that the service reports failure, leaves no execution marker,
and leaves no service cgroup behind.

```sh
vm/lab.py --timeout 90 deploy --build-in-guest --linked \
  --base vm/state/artix.storage-r20.qcow2 --output vm/state/artix.caps-r22.qcow2
vm/lab.py test caps --image vm/state/artix.caps-r22.qcow2
vm/lab.py test smoke --image vm/state/artix.caps-r22.qcow2
vm/lab.py test dinit --image vm/state/artix.caps-r22.qcow2
```

## Enforcement results

| Guest case | Verified result |
| --- | --- |
| Root with an empty bound | All five capability masks were zero and the ownership change failed. |
| Root bounded to `CAP_CHOWN` | The permitted, effective and bounding masks each contained only the configured capability. The ownership change succeeded. |
| UID 65200 with a bound and no ambient grant | Only the bounding mask contained the capability. The ownership change failed. |
| UID 65200 with an ambient grant | All five masks contained only `CAP_CHOWN`. The ownership change succeeded across exec with `NoNewPrivileges=yes`. |
| File capability outside the bound | The kernel rejected exec of a copy of `chown` carrying the capability, with `NoNewPrivileges=no`. |
| Unconfigured root service after the restricted launches | The normal capability set remained available and the ownership change succeeded. |
| Ambient grant absent from PID 1's bound | The launch failed with EPERM, and the service produced neither a marker nor a remaining cgroup. |

The full suite and restricted PID 1 test both shut down cleanly. The normal
packaged smoke boot and Dinit recovery also passed. The user-manager
integration test verified rejection before exec. Capability masks and operations · Restricted PID 1 trace · Smoke test · Dinit recovery

The first r22 restricted boot passed the guest assertions. Its kernel poweroff
message split the final clean shutdown field and the captured remainder had no
newline. The original recorder omitted the mount count. The updated recorder
recovers a canonical zero count when QEMU exits cleanly after the kernel
poweroff marker. Initial restricted trace

The prior r21 deployment completed inside the guest, but the host filesystem
ran out of available space while the lab attempted a raw conversion for
missing extracted boot artifacts. That attempt produced no capability test
result. The r22 build adds a direct check against the inherited bounding set
before granting ambient capabilities. [Capability reference](../../../docs/capabilities.md)

## Startup cost with an empty capability configuration

All 30 paired boots completed on the same Artix guest and matched console
workload. The workload had no capability directives and each pair ran in
alternating order. The runner calls the staged r20 executable `candidate`
and the installed r22 executable `reference`. The table reports r22 minus
r20. All samples · Full statistics · [Distribution plot](boot-regression/distribution.svg) · Configuration and backing hashes

| Metric | r20 median | r22 median | Median paired difference | 95% median rank interval |
| --- | ---: | ---: | ---: | ---: |
| Manager handoff to workload readiness | 36.00 ms | 36.26 ms | +1.94 ms | +0.15 to +4.91 ms |
| QEMU launch to serial login | 2,346.24 ms | 2,358.47 ms | +16.97 ms | −1.39 to +32.94 ms |
| PID 1 PSS | 1,521 KiB | 1,565 KiB | +13 KiB | +4 to +44 KiB |
| PID 1 read calls at readiness | 2,279 | 2,279 | 0 | 0 to 0 |

The packaged manager ELF grew from 1,000,424 bytes to 1,008,616 bytes.
These samples measure the change between package builds. Attribution to particular instructions or allocations requires profiling. Host
file caches and background activity were uncontrolled. This series leaves
configured-capability launch cost and desktop startup unmeasured.
Staged executable hashes

```sh
vm/lab.py --timeout 90 deploy --refresh-fixtures --compare-guest --linked \
  --base vm/state/artix.caps-r22.qcow2 --output vm/state/artix.compare-caps-r22.qcow2 \
  --compare-candidate vm/state/packages/artix.storage-r20/rynit-0.1.0-20-x86_64.pkg.tar.zst
python3 benchmarks/compare.py --builds --pairs 30 --image vm/state/artix.compare-caps-r22.qcow2
python3 benchmarks/compare_plot.py SAMPLES.json distribution.svg
```
