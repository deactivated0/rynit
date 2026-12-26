#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_OPENRC_DESKTOP_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ -x /usr/bin/openrc-init && -x /usr/bin/openrc-run ]]
init_wrapper=${1:?path to the benchmark OpenRC init wrapper is required}
[[ -f $init_wrapper ]]

ip link set lo up
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
[[ -n $nic ]]
cache=$(mktemp -d /run/rynit-openrc-desktop.XXXXXXXX)
chmod 755 "$cache"
cleanup() {
    dhcpcd -4 -x "$nic" >/dev/null 2>&1 || true
    gpgconf --homedir /etc/pacman.d/gnupg --kill all >/dev/null 2>&1 || true
    rm -rf -- "$cache"
}
trap cleanup EXIT
dhcpcd -4 -w -t 20 "$nic"

declare -A package_files=()
for name in openrc dbus-openrc elogind-openrc; do
    url=$(pacman -Sddp --print-format '%l' "$name")
    package="$cache/${url##*/}"
    pacman -Sddw --noconfirm --cachedir "$cache" "$name"
    [[ -f $package ]]
    if [[ ! -f $package.sig ]]; then
        curl --fail --silent --show-error --location --proto '=https' -o "$package.sig" "$url.sig"
    fi
    pacman-key --verify "$package.sig" "$package"
    package_files[$name]=$package
    sha256sum "$package"
done

install -d -m755 /etc/init.d /etc/conf.d /etc/runlevels/{sysinit,boot,default}
extract_service() {
    local package=$1 service=$2 temporary
    temporary=$(mktemp "$cache/service.XXXXXXXX")
    bsdtar -xOf "$package" "etc/init.d/$service" > "$temporary"
    [[ -s $temporary ]]
    bash -n "$temporary"
    install -o root -g root -m755 "$temporary" "/etc/init.d/$service"
    rm -f "$temporary"
}

for service in devfs procfs sysfs udev udev-trigger udev-settle localmount bootmisc hostname; do
    extract_service "${package_files[openrc]}" "$service"
done
extract_service "${package_files[dbus-openrc]}" dbus
extract_service "${package_files[elogind-openrc]}" elogind
install -o root -g root -m755 "$init_wrapper" /usr/lib/rynit/guest-openrc-desktop-init

# The initramfs has already checked and mounted the root filesystem before
# OpenRC starts. These explicit providers satisfy localmount's normal Artix
# dependencies without repeating an fsck against the live root.
cat > /etc/init.d/fsck <<'SERVICE'
#!/usr/bin/openrc-run
description="Root filesystem check completed by the Artix initramfs"
depend() {
    before localmount
}
start() {
    ebegin "Using the initramfs filesystem check result"
    eend 0
}
SERVICE
cat > /etc/init.d/root <<'SERVICE'
#!/usr/bin/openrc-run
description="Root filesystem mounted by the Artix initramfs"
depend() {
    before localmount
}
start() {
    ebegin "Using the initramfs mounted root filesystem"
    eend 0
}
SERVICE
cat > /etc/init.d/rynit-openrc-hostname <<'SERVICE'
#!/usr/bin/openrc-run
description="Set the benchmark guest hostname without inetutils"
start() {
    local hostname
    if ! IFS= read -r hostname < /etc/hostname || [[ -z $hostname ]]; then
        eerror "Cannot read a hostname from /etc/hostname"
        return 1
    fi
    ebegin "Setting hostname to $hostname"
    printf '%s\n' "$hostname" > /proc/sys/kernel/hostname
    eend $?
}
SERVICE
chmod 755 /etc/init.d/fsck /etc/init.d/root /etc/init.d/rynit-openrc-hostname

cat > /etc/init.d/rynit-openrc-loopback <<'SERVICE'
#!/usr/bin/openrc-run
description="Rynit desktop benchmark loopback interface"
start() {
    ebegin "Configuring loopback interface"
    /usr/bin/ip link set lo up
    eend $?
}
SERVICE
cat > /etc/init.d/rynit-openrc-desktop-ready <<'SERVICE'
#!/usr/bin/openrc-run
description="Rynit desktop benchmark system readiness marker"
depend() {
    need elogind udev-settle
}
start() {
    ebegin "Reporting desktop system readiness"
    printf '%s\n' RYNIT_OPENRC_DESKTOP_SYSTEM_READY >/dev/ttyS0
    eend $?
}
SERVICE
cat > /etc/init.d/rynit-openrc-getty <<'SERVICE'
#!/usr/bin/openrc-run
description="Rynit desktop benchmark serial login"
supervisor=supervise-daemon
command=/usr/bin/agetty
command_args="--keep-baud 115200 ttyS0 vt220"
pidfile=/run/rynit-openrc-getty.pid
respawn_delay=1
respawn_max=0
depend() {
    need rynit-openrc-desktop-ready
}
SERVICE
chmod 755 /etc/init.d/rynit-openrc-loopback /etc/init.d/rynit-openrc-desktop-ready /etc/init.d/rynit-openrc-getty

printf 'hostname="rynit-lab"\n' > /etc/conf.d/hostname
printf '%s\n' 'rc_parallel="YES"' 'rc_logger="NO"' 'rc_nocolor="YES"' > /etc/rc.conf
rm -f /etc/runlevels/sysinit/* /etc/runlevels/boot/* /etc/runlevels/default/*
for service in devfs procfs sysfs udev udev-trigger udev-settle fsck root; do
    ln -s "/etc/init.d/$service" "/etc/runlevels/sysinit/$service"
done
for service in localmount bootmisc rynit-openrc-hostname; do
    ln -s "/etc/init.d/$service" "/etc/runlevels/boot/$service"
done
for service in rynit-openrc-loopback dbus elogind rynit-openrc-desktop-ready rynit-openrc-getty; do
    ln -s "/etc/init.d/$service" "/etc/runlevels/default/$service"
done

install -d -m755 /var/lib/rynit-lab
{
    printf 'source=Artix pacman package database; signature-verified archives, scripts extracted without installing conflicting init providers\n'
    for name in openrc dbus-openrc elogind-openrc; do
        version=$(pacman -Si "$name" | awk -F ': *' '$1 == "Version" { print $2; exit }')
        printf '%s %s\n' "$name" "$version"
    done
} > /var/lib/rynit-lab/openrc-desktop-packages.txt
for service in devfs procfs sysfs udev udev-trigger udev-settle fsck root localmount bootmisc rynit-openrc-hostname dbus elogind rynit-openrc-loopback rynit-openrc-desktop-ready rynit-openrc-getty; do
    [[ -x /etc/init.d/$service ]]
done
echo RYNIT_OPENRC_DESKTOP_SETUP_COMPLETE
