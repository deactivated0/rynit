# Service syscall filtering in Artix KVM

New to these terms? See the [plain-language guide to timing, RAM, and statistics](../../reading-guide.md).

The r23 system and tools packages were built inside the Artix guest. The
test applies `SeccompProfile=hardened` to services and compares actual kernel
responses with controls using the same credentials. The controls succeed
with `NoNewPrivileges=yes` in both cases.

| Guest case | Verified result |
| --- | --- |
| Unfiltered service running as UID 65200 | The service read its own process memory through `process_vm_readv`. |
| Filtered service and its execed descendant running as UID 65200 | Both received `EPERM` for the same call. |
| Filtered native process attempting x32 and legacy x32 number ranges | Both subprocesses terminated with `SIGSYS`. |
| Unfiltered and filtered root services | The unfiltered service mounted and unmounted tmpfs. The filtered service received `EPERM` when it attempted the mount. |
| Filtered service in a separate user manager | The filter persisted across exec and applied to its descendant. |
| Unrestricted service after the restricted launches | The same UID 65200 retained access to `process_vm_readv`. |

The seccomp and capability boots powered off with the root filesystem
read-only and zero remaining managed mounts. The packaged smoke test, Dinit
recovery, Rust workspace tests, and host lab and benchmark unit suites also
passed. Seccomp trace · Capability trace · Restricted capability trace · Smoke trace · Dinit recovery trace

The default Rynit GRUB entry reached serial login, and Dinit recovery still
reached login after its diagnostic-marker service was deliberately broken in
a disposable overlay. Default GRUB trace · Dinit recovery fault trace

The kernel's final console message split the manager's shutdown record in
two smoke attempts. The first report omitted the mount count. The first
retry reached poweroff but failed the stricter host check when a serial read
split a CRLF boundary. The recorder now preserves intervening whitespace and
retains the partial record across that read boundary. The strict rerun
verified the zero count and kernel poweroff. First retry · Strict rerun

```sh
vm/lab.py --timeout 90 deploy --build-in-guest --linked \
  --base vm/state/artix.caps-r22.qcow2 --output vm/state/artix.seccomp-r23.qcow2
vm/lab.py test seccomp --image vm/state/artix.seccomp-r23.qcow2
vm/lab.py test caps --image vm/state/artix.seccomp-r23.qcow2
vm/lab.py test smoke --image vm/state/artix.seccomp-r23.qcow2
vm/lab.py test grub --image vm/state/artix.seccomp-r23.qcow2
vm/lab.py test dinit --image vm/state/artix.seccomp-r23.qcow2
vm/lab.py test dinit-marker-failure --image vm/state/artix.seccomp-r23.qcow2
```

## Default boot path

The 30 matched pairs used the shared Artix console workload with seccomp
unconfigured for every service. Runs alternated between the two builds on the
same disk, kernel, and initramfs with four vCPUs and 4 GiB RAM. Host caches and
background activity were uncontrolled. The comparison harness labels the
staged r22 executable `candidate` and the installed r23 executable
`reference`. The differences below are r23 minus r22. All samples · Full statistics · [Distribution](boot-regression/distribution.svg) · Configuration · Executable hashes

| Metric | r22 median | r23 median | Median paired difference | 95% median rank interval |
| --- | ---: | ---: | ---: | ---: |
| Manager handoff to workload readiness | 33.46 ms | 33.84 ms | +0.82 ms | −2.87 to +2.93 ms |
| QEMU launch to serial login | 2,374.66 ms | 2,367.81 ms | +2.51 ms | −11.55 to +10.93 ms |
| PID 1 RSS | 2,932 KiB | 2,952 KiB | +4 KiB | 0 to +24 KiB |
| PID 1 PSS | 1,505 KiB | 1,525 KiB | +4 KiB | +1 to +24 KiB |
| PID 1 read calls at readiness | 2,280 | 2,279.5 | 0 | 0 to 0 |

All 60 boots reached readiness. The readiness and login intervals cross
zero. Both packaged manager executables were 1,008,616 bytes. This benchmark
measures default boot in the console workload. The cost of installing and
running the filter on configured services remains unmeasured.

```sh
vm/lab.py --timeout 90 deploy --refresh-fixtures --compare-guest --linked \
  --base vm/state/artix.seccomp-r23.qcow2 --output vm/state/artix.compare-seccomp-r23.qcow2 \
  --compare-candidate vm/state/packages/artix.caps-r22/rynit-0.1.0-22-x86_64.pkg.tar.zst
python3 benchmarks/compare.py --builds --pairs 30 --image vm/state/artix.compare-seccomp-r23.qcow2
python3 benchmarks/compare_plot.py SAMPLES.json distribution.svg
```
