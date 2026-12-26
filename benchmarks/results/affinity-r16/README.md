# CPU affinity and startup measurements on Artix KVM

Release 16 adds `CPUAffinity=` for service processes. The guest verified CPU 0 for both a service and a detached child, then confirmed that stopping the service removed both processes. A mask for CPUs 0–1 was accepted on the four-vCPU guest and rejected on the one-vCPU guest. A request for CPUs 0 and 1023 failed without leaving a service cgroup behind. Both guest sizes completed smoke testing and clean shutdown. The Dinit recovery entry reached its marker and serial login. Four-vCPU smoke · Single-vCPU smoke · Dinit recovery

Nine additional guest suites passed on the same release 16 image: activation, sockets, forking, mounts, automounts, native fstab, persistent logging across two boots, session management and the headless desktop session. Guest reports and serial logs

The matched boot workload uses no affinity directives. All 30 untraced pairs completed. Median manager-to-ready time was 33.28 ms for release 15 and 37.82 ms for release 16. The median paired difference was 5.12 ms slower for release 16, with individual pairs ranging from 14.61 ms faster to 18.94 ms slower. The host cache and background activity were uncontrolled. Release 15 appears as `candidate` and release 16 as `reference` in the collected data. Configuration · Samples · Statistics · [Plot](boot-comparison/distribution.svg) · Binary hashes

The 30-pair identical-binary control ran release 16 from both the staged and installed locations. Both files had identical SHA-256 hashes. The installed location was 1.41 ms slower by the paired median, with a nominal 95% median rank interval of −0.39 to +4.63 ms. The corresponding interval for the release 15–16 comparison is −1.51 to +8.07 ms. Both intervals span zero. The control demonstrates measurable spread even with identical binaries. The two series used separate linked images and were run at different times, so their medians cannot be subtracted to isolate a code effect. Control staging and hashes · Control samples · Control statistics · Release comparison statistics

Ten additional pairs used intrusive syscall tracing. There were zero PID 1 `sched_setaffinity` entries. The median paired difference from benchmark entry through the first successful PID 1 `execve` return was +2.02 ms for release 16. The median paired difference from that return to workload readiness was +1.17 ms. Both intervals were observed in every trace. The first interval ends before the target manager reaches its service launch code and includes the execution handoff and kernel scheduling. These are per-interval medians, which need not add to the median of the full interval. The trace results leave the cause of the untraced slowdown unresolved. Trace summary · Raw attempts

```sh
vm/lab.py --timeout 120 test smoke --image vm/state/artix.affinity-r16-verified.qcow2
vm/lab.py --memory 1024 --cpus 1 --timeout 120 test smoke --image vm/state/artix.affinity-r16-verified.qcow2
vm/lab.py --timeout 65 test dinit --image vm/state/artix.affinity-r16-verified.qcow2
python benchmarks/compare.py --builds --pairs 30 --timeout 25 --image vm/state/artix.compare-affinity-r16.qcow2
python benchmarks/compare.py --builds --trace --pairs 10 --timeout 60 --image vm/state/artix.compare-affinity-r16.qcow2
python benchmarks/trace_syscalls.py benchmarks/results/affinity-r16/syscall-profile
```

Reproduce the identical-binary control with the release 16 package and installed guest:

```sh
vm/lab.py --timeout 90 deploy --refresh-fixtures --compare-guest \
  --compare-candidate vm/state/packages/artix.affinity-r16/rynit-0.1.0-16-x86_64.pkg.tar.zst \
  --linked --base vm/state/artix.affinity-r16-verified.qcow2 \
  --output vm/state/artix.compare-affinity-aa-r16.qcow2
python benchmarks/compare.py --builds --pairs 30 --timeout 25 --image vm/state/artix.compare-affinity-aa-r16.qcow2
python benchmarks/compare.py --summarize-run benchmarks/results/affinity-r16/identical-binary-control
```
