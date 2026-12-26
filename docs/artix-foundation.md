# Artix device and system bus profile

The optional `rynit-artix` package installs native units for the Artix `udev` and `dbus` packages. On a Rynit test boot, append `rynit.target=artix-foundation.target` to the guest kernel command line. To activate the profile in an existing guest session, run `rynctl daemon-reload` followed by `rynctl start artix-foundation.target`. The profile includes the local console workload, initial device enumeration and the system bus. Its readiness marker covers those prerequisites.

`udevd.service` supervises the foreground device daemon. A short-lived external receiver accepts its readiness datagram only with kernel credentials matching the supervised process. `udev-subsystems.service` starts after that notification and replays subsystem events. `udev-coldplug.service` submits device events and waits for its own batch, with block and network devices submitted first. Use `Requires=devices.target` when a unit needs those initial device events to have completed. Hotplug remains with udev. [udevadm trigger and settle semantics](https://www.freedesktop.org/software/systemd/man/latest/udevadm.html) · [Notification protocol](https://www.freedesktop.org/software/systemd/man/latest/sd_notify.html)

`dbus.service` supervises the foreground bus using the distribution's system configuration and its normal user drop. The Rust launcher keeps the main PID across `exec` and uses a short-lived child to forward the bus's inherited address line to Rynit's private readiness channel. The unit allows the upstream D-Bus privileged activation helper through its `NoNewPrivileges=no` setting. Use `Requires=dbus.service` to order a unit after the system bus can accept connections. [D-Bus launch options and configuration](https://dbus.freedesktop.org/doc/dbus-daemon.1.html)

Install the optional `elogind` dependency to use `artix-session.target`. This target adds the supervised `org.freedesktop.login1` service to the device and bus profile. It allows Artix's existing `pam_elogind` module to create a login session and set its runtime directory. The VM test opens and closes a non-root session through the stock PAM `login` account and session stack. [Elogind](https://github.com/elogind/elogind) · [PAM session lifecycle](https://man7.org/linux/man-pages/man3/pam_open_session.3.html) · [Session verification](../benchmarks/results/artix-session-r3/README.md)

`vm/lab.py test interactive` checks password rejection, authentication, a shell command, and logout through the real Artix serial getty. The account exists only in the VM test overlay. [Serial console evidence](../benchmarks/results/artix-interactive/README.md)

```sh
vm/lab.py deploy --build-in-guest --with-extras artix --linked \
  --base vm/state/artix.fstab.verified.qcow2 \
  --output vm/state/artix.foundation.test.qcow2
vm/lab.py --timeout 65 test artix --image vm/state/artix.foundation.test.qcow2
vm/lab.py --timeout 65 test session --image vm/state/artix.foundation.test.qcow2
vm/lab.py --timeout 45 test interactive --image vm/state/artix.foundation.test.qcow2
vm/lab.py --timeout 60 test dinit --image vm/state/artix.foundation.test.qcow2
```

## NetworkManager profile

Install the Artix `networkmanager` package alongside `rynit-artix`, configure the desired NetworkManager connection and activate `artix-network.target`. Give NetworkManager sole ownership of the interfaces it manages. `networkmanager.service` waits for local filesystems, device coldplug, and D-Bus, while `network-online.target` waits up to 25 seconds for NetworkManager to report an active connection with `nm-online`. `artix-network.target` pulls in `network-online.target`. Native NFS and CIFS mounts depend on `network-online.target` and are grouped under `remote-fs.target`, so they start after local filesystems and the network check without introducing a cycle through `default.target`. Services that only need the daemon process can depend on `networkmanager.service`; services that need the boot-time connection check can depend on `network-online.target`. [NetworkManager nm-online manual](https://www.networkmanager.dev/docs/api/latest/nm-online.html)

The online check follows NetworkManager's active-connection policy. Configure the profile's address-family requirements explicitly if a service depends on IPv4 or IPv6. The target records startup readiness and depends on the daemon remaining up. Applications handle subsequent link changes and remote endpoint availability. Artix KVM verifies IPv4 DHCP, the local VirtIO gateway, NetworkManager restart, and wired link recovery without restarting NetworkManager. A separate `mac80211_hwsim` test verifies WPA2 association, IPv4 DHCP, configured local IPv6, A/AAAA DNS resolution, gateway access, and automatic reassociation after a simulated access point disappears and returns, without restarting NetworkManager. On this simulated adapter NetworkManager retained state 100 while the client was administratively down; the separate AP-loss phase did observe state 30 and a new association. Physical adapters, SLAAC, IPv6 default routing, external DNS, and remote services remain unverified. [Virtual Wi-Fi evidence](../benchmarks/results/artix-wifi-r1/README.md) · [Wired link recovery evidence](../benchmarks/results/artix-network-link-r1/README.md) · [Earlier wired guest evidence](../benchmarks/results/artix-network/README.md)

Run the isolated Wi-Fi test with `vm/lab.py test wifi --image IMAGE`. It installs `iw`, `hostapd`, `dnsmasq`, and `wpa_supplicant` only into its disposable guest overlay and removes the overlay after success. Failed overlays are preserved with their serial output for diagnosis.

## Seat access through seatd

Install Artix's `seatd` package alongside `rynit-artix` and start `seatd.service` for sessions using the libseat seatd backend. The unit starts after initial device enumeration and reaches readiness when seatd signals that its socket is ready to accept clients. Its socket is owned by root and the distribution's `seat` group. Grant that group only to trusted local users who need mediated access to input and display devices. A user must log in again after their group membership changes. [seatd manual](https://man.archlinux.org/man/seatd.1)

For a compositor using seatd, set `LIBSEAT_BACKEND=seatd` in the compositor session. Seatd deals with seat access. Session authentication and policy are configured separately.

## Desktop authorization through polkit

Install Artix's `polkit` package alongside `rynit-artix`. A unit that needs the system authority during startup can declare `Requires=polkit.service`. Rynit waits for the system bus to activate the distribution's `org.freedesktop.PolicyKit1` service. This uses the same activation path as desktop applications and leaves the daemon under D-Bus activation. The Rynit unit records completion of the startup check. D-Bus can activate the authority again after it exits. [polkitd manual](https://freedesktop.org/software/polkit/docs/latest/polkitd.8.html)

Interactive requests need an authentication agent in the user's desktop session. The profile leaves system authorization rules and agent selection to the administrator.
