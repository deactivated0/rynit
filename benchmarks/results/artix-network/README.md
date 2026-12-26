# NetworkManager on Artix KVM

The optional Artix profile starts NetworkManager in the foreground. Its separate online service waits for an active connection and gates `artix-network.target`. The guest test installs Artix NetworkManager into a disposable overlay, checks package ownership of the Rynit units, and gives the VirtIO interface an explicit IPv4 DHCP profile. It checks the active profile, dynamic address, default route and ICMP reachability of the virtual gateway. The test then stops NetworkManager, checks the old PID and target state, and repeats the checks after starting the target again.

The initial test directly staged the new units and passed. A later package build on the release 17 image ran out of guest disk space during package installation. The final build starts from the earlier desktop image. The build script now cleans its own work directory and requests cleanup of makepkg intermediates after each build. Initial integration · Disk space failure

The packaged `rynit-artix 0.1.0-6` run passed with NetworkManager 1.58.1-3, followed by a clean shutdown and a separate successful Dinit recovery boot. Package build · Packaged guest test · Dinit recovery

This workload covers wired IPv4 and the local gateway. Wi-Fi, IPv6, DNS, remote endpoints and real hardware remain separate validation.

```sh
vm/lab.py --timeout 240 deploy --build-in-guest --with-extras artix --linked \
  --base vm/state/artix.desktop.standalone.qcow2 \
  --output vm/state/artix.network-r6.qcow2
vm/lab.py --timeout 120 test network --image vm/state/artix.network-r6.qcow2
vm/lab.py --timeout 65 test dinit --image vm/state/artix.network-r6.qcow2
```
