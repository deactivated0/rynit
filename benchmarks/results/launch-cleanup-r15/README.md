# Failed-launch cleanup on Artix KVM

Release `0.1.0-14` failed the new guest regression check: a service that could not apply an infinite descriptor limit left its service cgroup behind. Reproduction trace · Result

Release `0.1.0-15` retains cgroup ownership in a launch guard until the process is successfully spawned. Early returns attempt to remove the cgroup; the kernel rejects removal if it remains populated. The guest performed 12 failed starts each for an unachievable resource limit and a missing executable, checked the cgroup disappeared after each attempt, and checked that PID 1's descriptor count grew by no more than one. The default target stayed active. The full smoke suite and clean shutdown passed on four vCPUs with 4 GiB RAM and one vCPU with 1 GiB RAM. Dinit recovery reached its marker and serial login. Four-vCPU trace · Single-vCPU trace · Dinit recovery

For the boot comparison, the benchmark's `candidate` is release 14 and its `reference` is release 15. All 30 pairs completed on the same Artix image, kernel, four vCPUs, 4 GiB RAM, and a console and three-worker workload. The median manager-entry-to-ready time was 32.89 ms for release 14 and 34.93 ms for release 15. The median paired old-minus-new difference was −1.21 ms, with paired differences ranging from −9.38 to 10.25 ms. Host cache and background activity were uncontrolled; the series shows a possible overhead signal but does not establish its cause. The workload did not trigger the failure path. Samples · Statistics · Configuration · [Distribution](boot-comparison/distribution.svg) · Binary hashes

A second 30-pair run on the same image also completed without failures. Its median times were 35.07 ms for release 14 and 37.43 ms for release 15; the median paired old-minus-new difference was −1.89 ms, ranging from −18.39 to 16.48 ms. Across both series, release 15 was slower in 37 of 60 pairs and the combined median new-minus-old difference was 1.29 ms. This is a repeatable direction in two limited samples, not proof that the launch guard caused the difference. PID 1's median read syscall count was 2279 versus 2280 in the first series and 2279 versus 2279.5 in the second; this does not measure other syscall types or CPU cycles. Host cache and background load remained uncontrolled. Repeat samples · Repeat statistics · [Repeat distribution](boot-comparison-repeat/distribution.svg)

The guest probe found no `perf`, `strace` or `bpftrace` installed, and reported `perf_event_paranoid=2`. More direct profiling of the successful launch path remains necessary to explain the timing signal. Probe trace

```sh
vm/lab.py --timeout 120 test smoke --image vm/state/artix.launch-cleanup-r15.qcow2
vm/lab.py --memory 1024 --cpus 1 --timeout 120 test smoke --image vm/state/artix.launch-cleanup-r15.qcow2
vm/lab.py --timeout 65 test dinit --image vm/state/artix.launch-cleanup-r15.qcow2
python benchmarks/compare.py --builds --pairs 30 --timeout 25 --image vm/state/artix.compare-launch-r15.qcow2
```
