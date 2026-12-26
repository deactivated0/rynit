# Detached process-tree cleanup on Artix KVM

The `0.1.0-11` packaged guest ran a service whose child created a separate session and ignored SIGTERM. The test confirmed the child remained in the service cgroup. On an ordinary service stop, Rynit removed both processes and the cgroup. A second start killed the main process to simulate a crash. Rynit removed the detached child and cgroup, marked the service failed and kept the default target active. Four-vCPU smoke trace · Single-vCPU smoke trace

The same suite included watchdog expiry and recovery, task-limit enforcement, occupied-cgroup protection and clean system shutdown. It passed with four vCPUs and 4 GiB guest RAM, and with one vCPU and 1 GiB. Dinit recovery reached its serial login on the test image. The tests used linked QCOW2 images with disposable guest writes. Four-vCPU result · Single-vCPU result · Dinit recovery

```sh
vm/lab.py --timeout 85 test smoke --image vm/state/artix.treekill.verified.qcow2
vm/lab.py --memory 1024 --cpus 1 --timeout 100 test smoke --image vm/state/artix.treekill.verified.qcow2
vm/lab.py --timeout 65 test dinit --image vm/state/artix.treekill.verified.qcow2
```
