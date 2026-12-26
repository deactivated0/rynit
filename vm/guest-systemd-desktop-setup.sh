#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SYSTEMD_DESKTOP_SETUP_FAILED line=$LINENO' ERR

[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(findmnt -n -o SOURCE /) == /dev/vda1 ]]
[[ $(blkid -s LABEL -o value /dev/vda1) == RYNIT_ARCH ]]
[[ $(blkid -s LABEL -o value /dev/vdb) == RYNIT_SEED ]]

seed=/run/seed
mountpoint -q "$seed"

# QEMU user networking is isolated to this guest. A static address avoids
# requiring a DHCP client in the minimal Arch bootstrap root.
ip link set lo up
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
[[ -n $nic ]]
ip link set "$nic" up
ip address replace 10.0.2.15/24 dev "$nic"
ip route replace default via 10.0.2.2 dev "$nic"
rm -f /etc/resolv.conf
printf 'nameserver 10.0.2.3\n' > /etc/resolv.conf
getent ahostsv4 archlinux.org >/dev/null
install -d -m755 /etc/pacman.d
printf 'Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n' > /etc/pacman.d/mirrorlist
install -d -o root -g root -m700 /etc/pacman.d/gnupg
if [[ ! -f /etc/pacman.d/gnupg/pubring.kbx ]]; then
    pacman-key --init
fi
pacman-key --populate archlinux

packages=(dbus diffutils polkit polkit-gnome labwc wayland-utils quickshell
          pipewire pipewire-audio pipewire-pulse wireplumber rtkit)
if [[ -e /var/lib/pacman/db.lck ]]; then
    if pgrep -x pacman >/dev/null; then
        echo RYNIT_SYSTEMD_DESKTOP_SETUP_FAILED active-pacman-lock
        exit 1
    fi
    rm -f /var/lib/pacman/db.lck
fi
pacman -Syu --noconfirm --needed "${packages[@]}"
for package in rynit-0.1.0-68-x86_64.pkg.tar.zst \
               rynit-tools-0.1.0-68-x86_64.pkg.tar.zst \
               rynit-services-0.1.0-68-x86_64.pkg.tar.zst \
               rynit-artix-0.1.0-21-x86_64.pkg.tar.zst; do
    [[ -f $seed/packages/$package ]]
done
core_packages_current=1
for package in rynit=0.1.0-68 rynit-tools=0.1.0-68 rynit-services=0.1.0-68; do
    name=${package%%=*}
    version=${package#*=}
    if ! pacman -Q "$name" 2>/dev/null | grep -Fxq "$name $version"; then
        core_packages_current=0
    fi
done
if (( ! core_packages_current )); then
    # The Arch comparison bootstrap copied these current-source binaries
    # without package ownership. Replace only unowned paths so the saved r68
    # packages can register and own their files normally.
    for path in /usr/bin/rynit /usr/bin/rynctl /usr/lib/rynit/rynit-hostname; do
        if [[ -e $path || -L $path ]] && ! pacman -Qo "$path" >/dev/null 2>&1; then
            rm -f -- "$path"
        fi
    done
    pacman -U --noconfirm \
        "$seed/packages/rynit-0.1.0-68-x86_64.pkg.tar.zst" \
        "$seed/packages/rynit-tools-0.1.0-68-x86_64.pkg.tar.zst" \
        "$seed/packages/rynit-services-0.1.0-68-x86_64.pkg.tar.zst"
fi
# The integration package ships an SDDM tmpfiles rule even though this
# headless fixture does not install a display manager. Provide its locked-down
# service account so the normal package hook can validate that rule.
if ! getent passwd sddm >/dev/null; then
    useradd --system --no-create-home --home-dir /var/lib/sddm \
        --shell /usr/bin/nologin sddm
fi
# etmpfiles is Artix-specific; the systemd root provides the corresponding
# systemd-tmpfiles implementation. Bypass package dependency metadata only for
# this already-built optional integration package in the disposable Arch VM.
if ! pacman -Q rynit-artix 2>/dev/null | grep -Fxq 'rynit-artix 0.1.0-21'; then
    pacman -U --noconfirm --nodeps --nodeps \
        "$seed/packages/rynit-artix-0.1.0-21-x86_64.pkg.tar.zst"
fi
if [[ -f /usr/lib/tmpfiles.d/rynit-sddm.conf ]]; then
    systemd-tmpfiles --create /usr/lib/tmpfiles.d/rynit-sddm.conf
fi
pacman -Q rynit rynit-tools rynit-services rynit-artix

install -o root -g root -m755 "$seed/guest-interactive-account.sh" \
    /usr/lib/rynit/guest-interactive-account
install -o root -g root -m755 "$seed/guest-desktop-session.sh" \
    /usr/lib/rynit/guest-desktop-session
install -o root -g root -m755 "$seed/guest-systemd-desktop-ready.sh" \
    /usr/lib/rynit/guest-systemd-desktop-ready

cat > /usr/lib/systemd/system/rynit-interactive-account.service <<'UNIT'
[Unit]
Description=Create the disposable Rynit desktop test login
After=systemd-logind.service dbus.service
Before=serial-getty@ttyS0.service

[Service]
Type=oneshot
ExecStart=/usr/lib/rynit/guest-interactive-account
RemainAfterExit=yes

[Install]
WantedBy=multi-user.target
UNIT

cat > /usr/lib/systemd/system/rynit-system-ready.service <<'UNIT'
[Unit]
Description=Verify systemd desktop prerequisites before serial login
Requires=rynit-interactive-account.service
After=rynit-interactive-account.service systemd-logind.service dbus.service polkit.service
Before=serial-getty@ttyS0.service

[Service]
Type=oneshot
ExecStart=/usr/lib/rynit/guest-systemd-desktop-ready
RemainAfterExit=yes

[Install]
WantedBy=multi-user.target
UNIT

[[ -x /usr/lib/polkit-1/polkitd ]]
[[ -f /usr/lib/systemd/system/polkit.service ]]
install -d -m755 /etc/systemd/system/multi-user.target.wants
for unit in polkit.service rynit-interactive-account.service rynit-system-ready.service; do
    ln -sfn "/usr/lib/systemd/system/$unit" "/etc/systemd/system/multi-user.target.wants/$unit"
done

install -d -m755 /var/lib/rynit-lab
{
    pacman -Q systemd dbus diffutils polkit polkit-gnome labwc wayland-utils quickshell \
        pipewire pipewire-audio pipewire-pulse wireplumber rtkit
    pacman -Q rynit rynit-tools rynit-services rynit-artix
} > /var/lib/rynit-lab/systemd-desktop-packages.txt
sync
echo RYNIT_SYSTEMD_DESKTOP_SETUP_COMPLETE
exec /usr/bin/reboot -f
