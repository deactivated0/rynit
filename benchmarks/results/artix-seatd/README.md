# seatd on Artix KVM

The guest used seatd 0.9.3-1 and rynit-artix 0.1.0-7. Rynit held service readiness until seatd sent its documented newline and closed the readiness pipe. A guest account in the `seat` group used the real libseat API to open and close `seat0`. A different unprivileged account could not open the seat. The suite checked socket ownership and mode, verified the supervised executable and socket removal on stop, reopened the seat after a restart, and shut down cleanly. Dinit recovery preserved serial login. Setup and package check · Seat test · Dinit recovery

The existing device hotplug and headless desktop tests also passed on this package. The headless desktop test uses its existing session path. Device test · Desktop test

The first fixture compile failed because GCC could not find its default linker. The test now selects the distro's GNU BFD linker explicitly, as the guest package build does. The workload verifies seat admission and lifecycle. Physical display, input device delegation and a compositor running through seatd remain unverified. Initial setup attempt

```sh
vm/lab.py --timeout 240 deploy --build-in-guest --with-extras artix --linked \
  --base vm/state/artix.network-r6.qcow2 \
  --output vm/state/artix.seatd-r7.qcow2
vm/lab.py --timeout 100 test seatd --image vm/state/artix.seatd-r7.qcow2
vm/lab.py --timeout 65 test dinit --image vm/state/artix.seatd-r7.qcow2
```
