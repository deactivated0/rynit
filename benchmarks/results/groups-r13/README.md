# Supplementary service groups on Artix KVM

The `0.1.0-13` guest package started a notification service as UID and GID 65534 with supplementary GIDs 12345 and 23456. The fixture successfully read a file accessible through GID 23456 and confirmed a root-only file returned permission denied. The guest checked all real, effective, saved and filesystem IDs, the exact supplementary group list, zero effective capabilities and `NoNewPrivs=1`. The full smoke suite passed and shut down cleanly with four vCPUs and 4 GiB RAM, and with one vCPU and 1 GiB RAM. Four-vCPU trace · Single-vCPU trace

The first Dinit recovery attempt ran concurrently with the smoke test. It reached a serial login prompt but the separate readiness marker was absent, and the harness timed out. The cause is unconfirmed. A subsequent isolated attempt observed both the marker and login prompt. First attempt · First result · Second attempt · Second result

```sh
vm/lab.py --timeout 120 test smoke --image vm/state/artix.groups.r13.qcow2
vm/lab.py --memory 1024 --cpus 1 --timeout 120 test smoke --image vm/state/artix.groups.r13.qcow2
vm/lab.py --timeout 65 test dinit --image vm/state/artix.groups.r13.qcow2
```
