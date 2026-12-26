# Cgroup controls and boot comparison on Artix KVM

The `0.1.0-14` package supports explicit service CPU and I/O weights and memory maximum, high, low and swap limits. In a disposable guest, a service used CPU weight 250, I/O weight 300, a 48 MiB memory maximum, a 64 MiB high boundary, 4 MiB low protection and zero swap. The test checked the cgroup files, triggered a child allocator that exceeded the limit, and checked `memory.events` for an OOM kill. The supervising service and default target remained active. The suite also verified default settings are restored on reuse of an empty cgroup and an occupied cgroup is left unchanged. It passed on four vCPUs with 4 GiB and one vCPU with 1 GiB; both shutdowns were clean. Four-vCPU trace · Single-vCPU trace · Dinit recovery

The kernel settings do not by themselves prove proportional scheduling or I/O behavior under contention; I/O weight effectiveness depends on the host storage stack and scheduler. The Rust integration test also verifies that a user manager refuses an explicitly configured cgroup policy before executing the service when it cannot provide one.

The boot comparison used the same Artix image, kernel, four vCPUs, 4 GiB RAM and a matched console and three-worker workload with **no custom cgroup controls**. The benchmark's `candidate` is the previous `0.1.0-13` PID 1, and its `reference` is the new `0.1.0-14` PID 1. All 30 pairs completed with alternating order. Median manager-entry-to-workload-ready time was 31.66 ms for the old build and 32.03 ms for the new build; the median paired old-minus-new difference was −0.028 ms. Paired differences ranged from −14.86 to 32.66 ms. Host cache and background activity were uncontrolled, so this does not establish a meaningful speed difference. It does not measure startup with controllers requested. All attempts · Statistics · Configuration · [Distribution](boot-comparison/distribution.svg) · Binary hashes

An initial attempt to stage the new candidate into the older installed image failed because the old configuration validator rejected the new directives. That failed setup is retained; the completed comparison reversed the installed and candidate builds. Failed setup

```sh
vm/lab.py --timeout 120 test smoke --image vm/state/artix.cgroup.r14-fixtures.qcow2
vm/lab.py --memory 1024 --cpus 1 --timeout 120 test smoke --image vm/state/artix.cgroup.r14-fixtures.qcow2
vm/lab.py --timeout 65 test dinit --image vm/state/artix.cgroup.r14-fixtures.qcow2
python benchmarks/compare.py --builds --pairs 30 --timeout 25 --image vm/state/artix.compare-cgroup-r14.qcow2
```
