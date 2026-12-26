# Artix NetworkManager link recovery

This is functional VM integration evidence, not a physical network adapter or
Wi-Fi result. A disposable Artix x86-64 guest ran under QEMU/KVM with a VirtIO
network adapter and QEMU user-mode NAT. The guest used Rynit 0.1.0-42,
`rynit-artix` 0.1.0-14, and NetworkManager 1.58.1-3. The Rynit package image
was `artix.dmgraph.qcow2`, SHA-256
`8cf1f963431d6e34a6f3fad2924222dc11bc1631ff39bd97bc5327dada556d53`.

The guest test checked that:

- `artix-network.target` waits for a DHCP connection on the VirtIO interface.
- NetworkManager uses the explicit lab profile, installs an IPv4 address and
  default route, and can reach the virtual gateway.
- Stopping and restarting NetworkManager reestablishes the connection with a
  new daemon PID.
- Bringing the interface down moves the NetworkManager device to state 20
  (unavailable). Bringing it back up automatically reconnects the same profile
  and restores the route and gateway reachability while retaining the same
  NetworkManager PID (`319` in this run).
- Rynit shuts down without forced cleanup, with root read-only and no managed
  mounts remaining.

The setup and test serial logs plus JSON summaries are stored beside this
report. Dinit recovery for the same package image is recorded in
luks-r29. Wi-Fi, IPv6, DNS resolution, remote
services, driver unload/reload, and physical network hardware remain
unverified.

## Reproduction

From the repository root, with the package image and its backing chain
available:

```sh
export RYNIT_LAB_STATE=$HOME/.cache/rynit-vm
python3 vm/lab.py --timeout 150 test network \
  --image "$RYNIT_LAB_STATE/artix.dmgraph.qcow2"
```
