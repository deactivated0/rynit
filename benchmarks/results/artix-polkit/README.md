# Polkit on Artix KVM

The packaged `rynit-artix 0.1.0-8` readiness unit activated Artix polkit 128-1 over the system D-Bus. The test's dependent service ran after activation and verified that the bus name belonged to the installed polkitd executable. A disposable policy allowed an unprivileged probe account and denied a second unprivileged account. The test terminated the daemon, restarted the readiness unit, verified a new D-Bus owner PID, and repeated both checks. The guest shut down cleanly and the base image passed a separate Dinit recovery boot. Guest setup · Authorization and recovery trace · Dinit recovery

The test policy and accounts exist only in the disposable test overlay. The installed profile uses Artix's D-Bus activation rules and makes no policy changes. Interactive authentication agents and desktop applications that prompt for polkit authorization remain unverified.

```sh
vm/lab.py --timeout 240 deploy --build-in-guest --with-extras artix --linked \
  --base vm/state/artix.seatd-r7.qcow2 \
  --output vm/state/artix.polkit-r8.qcow2
vm/lab.py --timeout 100 test polkit --image vm/state/artix.polkit-r8.qcow2
vm/lab.py --timeout 100 test dinit --image vm/state/artix.polkit-r8.qcow2
```
