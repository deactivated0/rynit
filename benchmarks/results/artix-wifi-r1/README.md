# NetworkManager virtual Wi-Fi integration

This Artix KVM test exercises NetworkManager over a software radio pair. It
does not use or represent a physical Wi-Fi adapter. The guest loads
`mac80211_hwsim` with two radios, runs a local WPA2 access point with hostapd,
serves DHCP with dnsmasq, and connects NetworkManager's station interface using
the packaged Rynit service profile. The exact image, kernel, initramfs, QEMU,
guest resources, and package versions are recorded in `configuration.json`.

The VM loaded both `wlan0` and `wlan1`, associated `wlan1` with SSID
`rynit-hwsim`, received `192.168.77.98/24` through DHCP, installed a default
route through `192.168.77.1`, and pinged the virtual gateway. The profile also
configured `fd42:77::2/64`, resolved the AP's A and AAAA records through the
local dnsmasq service, and pinged the IPv6 AP address. IPv6 uses an explicit
address in this harness because the Artix guest did not accept the simulated
router advertisements consistently; this run does not claim SLAAC or IPv6
default-route coverage. First, the test administratively brought `wlan1` down
and back up. While the kernel reported
`operstate=down`, NetworkManager still reported state 100 and the route showed
`linkdown`; after the interface came back up, address, route, and gateway
checks passed without restarting NetworkManager. Then the test stopped the
access point. NetworkManager changed to state 30; after the access point
returned, the autoconnect profile associated again without an explicit
`nmcli connection up`. The guest verified a new `AP-STA-CONNECTED` event, the
same NetworkManager PID (264 in this run), DHCP configuration, route, and
gateway reachability.

Rynit initialized in 15 ms and reported `wifi-lab.target` ready in 1,974 ms.
The guest shut down without forced cleanup, left the root filesystem read-only,
and had no managed mounts remaining. The same packaged base image also passed
the Dinit recovery boot to serial login and clean poweroff. Setup and test
serial logs, test JSON, both guest scripts, and the image-chain metadata are
preserved here.

Reproduce from the repository root:

```sh
export RYNIT_LAB_STATE=/path/to/writable/vm-state
python3 vm/lab.py --timeout 180 test wifi --image "$RYNIT_LAB_STATE/artix.fatlto.qcow2"
python3 vm/lab.py --timeout 60 test dinit --image "$RYNIT_LAB_STATE/artix.fatlto.qcow2"
```

The test validates WPA2 association, DHCP, local IPv4 and configured IPv6
connectivity, local A/AAAA DNS, client link recovery, and automatic
reassociation after the virtual access point returns. It does not cover IPv6
SLAAC, IPv6 default routing, remote services, physical regulatory-domain
behavior, driver reload, or physical Wi-Fi hardware. QEMU's software radios
are functional integration coverage, not RF or performance evidence.
