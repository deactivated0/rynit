# Process resource limits on Artix KVM

The packaged `0.1.0-12` manager started a notify service with separate descriptor soft and hard limits, no core dumps, a 256 MiB address-space limit, and a per-user process limit. The guest checked all four settings in `/proc/PID/limits`; the fixture also opened descriptors until the kernel returned `EMFILE`. A separate unit requested an unachievable infinite descriptor limit. Its start failed and the default target remained active. The full smoke test and clean shutdown passed with four vCPUs and 4 GiB RAM and with one vCPU and 1 GiB RAM. Four-vCPU trace · Single-vCPU trace · Dinit recovery

These are functional checks, not performance measurements. Linux exempts privileged processes from `RLIMIT_NPROC`; cgroup `TasksMax` is the service-wide containment mechanism. The fixture verifies the NPROC setting, not enforcement for an unprivileged account.

The package was built and installed inside the guest. The original host-side export was interrupted to avoid filling the filesystem. A later guest-based export recovered the packages and boot files from the retained image; their kernel and initramfs hashes match the base image used by these tests. Guest writes during the tests used disposable snapshots.

```sh
vm/lab.py --timeout 120 test smoke --image vm/state/artix.rlimits.verified.qcow2
vm/lab.py --memory 1024 --cpus 1 --timeout 120 test smoke --image vm/state/artix.rlimits.verified.qcow2
vm/lab.py --timeout 65 test dinit --image vm/state/artix.rlimits.verified.qcow2
```
