#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_RUNIT_DESKTOP_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ -x /usr/bin/pacman-key && -x /usr/bin/bsdtar ]]

ip link set lo up
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
[[ -n $nic ]]
cache=$(mktemp -d /run/rynit-runit-desktop.XXXXXXXX)
chmod 755 "$cache"
cleanup() {
    dhcpcd -4 -x "$nic" >/dev/null 2>&1 || true
    gpgconf --homedir /etc/pacman.d/gnupg --kill all >/dev/null 2>&1 || true
    rm -rf -- "$cache"
}
trap cleanup EXIT
dhcpcd -4 -w -t 20 "$nic"

# Extract signed Artix runit components without installing a second init-rc
# provider, running package hooks, or changing Dinit's recovery configuration.
packages=(runit runit-rc dbus-runit elogind-runit)
pacman -Sddw --noconfirm --cachedir "$cache" "${packages[@]}"
manifest=/var/lib/rynit-lab/runit-desktop-packages.txt
install -d -m755 "${manifest%/*}"
: > "$manifest"
declare -A package_roots=()
for archive in "$cache"/*.pkg.tar.zst; do
    [[ -f $archive ]]
    package_info=$(pacman -Qp "$archive")
    package_name=${package_info%% *}
    case " ${packages[*]} " in
        *" $package_name "*) ;;
        *) continue ;;
    esac
    if [[ ! -f $archive.sig ]]; then
        url=$(pacman -Sp --print-format '%l' "$package_name")
        curl --fail --silent --show-error --location --proto '=https' \
            -o "$archive.sig" "$url.sig"
    fi
    pacman-key --verify "$archive.sig" "$archive"
    printf '%s %s\n' "$package_info" "$(sha256sum "$archive" | awk '{print $1}')" >> "$manifest"
    unpack=$cache/unpacked/$package_name
    install -d -m755 "$unpack"
    bsdtar -x -f "$archive" -C "$unpack"
    package_roots[$package_name]=$unpack
done
for package in "${packages[@]}"; do
    [[ -n ${package_roots[$package]-} ]]
done

copy_tree() {
    local root=$1 source=$2 destination=$3
    [[ -d $root/$source ]]
    install -d -m755 "$destination"
    cp -a "$root/$source/." "$destination/"
}
copy_file() {
    local root=$1 source=$2 destination=$3
    [[ -f $root/$source ]]
    install -D -m755 "$root/$source" "$destination"
}

runit_root=${package_roots[runit]}
runit_rc_root=${package_roots[runit-rc]}
copy_tree "$runit_root" etc/runit /etc/runit
for binary in chpst pause runit runit-init runsv runsvchdir runsvdir sv svlogd utmpset; do
    copy_file "$runit_root" "usr/bin/$binary" "/usr/bin/$binary"
done
copy_tree "$runit_rc_root" usr/lib/rc /usr/lib/rc
for binary in modules-load rc-shutdown rc-sv rc-sysinit; do
    copy_file "$runit_rc_root" "usr/bin/$binary" "/usr/bin/$binary"
done
copy_file "$runit_rc_root" etc/rc/rc.conf /etc/rc/rc.conf

for package in dbus-runit elogind-runit; do
    root=${package_roots[$package]}
    service=${package%-runit}
    copy_tree "$root" "etc/runit/sv/$service" "/etc/runit/sv/$service"
done

[[ -x /etc/runit/sv/agetty-serial/run ]]
[[ -x /etc/runit/sv/udevd/run ]]
[[ -x /etc/runit/sv/dbus/run ]]
[[ -x /etc/runit/sv/elogind/run ]]
# Artix's serial getty derives its tty from the service directory name. Give
# the native service a physical ttyS0 name so runsv's resolved working path
# still selects QEMU's serial device.
install -d -m755 /etc/runit/sv/agetty-ttyS0
cp -a /etc/runit/sv/agetty-serial/. /etc/runit/sv/agetty-ttyS0/
install -d -m755 /etc/runit/runsvdir/rynit-desktop
rm -f /etc/runit/runsvdir/rynit-desktop/*
for service in udevd dbus elogind; do
    ln -s "/etc/runit/sv/$service" "/etc/runit/runsvdir/rynit-desktop/$service"
done
ln -s /etc/runit/sv/agetty-ttyS0 /etc/runit/runsvdir/rynit-desktop/agetty-ttyS0
ln -sfn rynit-desktop /etc/runit/runsvdir/current

ready=/etc/runit/sv/rynit-desktop-ready
install -d -m755 "$ready"
cat > "$ready/run" <<'SERVICE'
#!/usr/bin/bash
set -Eeuo pipefail
trap 'echo RYNIT_RUNIT_DESKTOP_READY_FAILED line=$LINENO >/dev/ttyS0' ERR
sv -w 60 check /run/runit/service/udevd
sv -w 60 check /run/runit/service/dbus
sv -w 60 check /run/runit/service/elogind
sv -w 60 check /run/runit/service/agetty-ttyS0
udevadm settle --timeout=30
dbus-send --system --print-reply --dest=org.freedesktop.login1 \
    /org/freedesktop/login1 org.freedesktop.DBus.Peer.Ping >/dev/null
for service in /run/runit/service/*; do
    printf 'RYNIT_RUNIT_SERVICE_STATUS %s ' "${service##*/}" >/dev/ttyS0
    sv status "$service" >/dev/ttyS0 2>&1 || true
done
printf '%s\n' RYNIT_RUNIT_DESKTOP_SYSTEM_READY >/dev/ttyS0
exec /usr/bin/pause
SERVICE
chmod 755 "$ready/run"
ln -s "$ready" /etc/runit/runsvdir/rynit-desktop/rynit-desktop-ready

init_wrapper=/usr/lib/rynit/guest-runit-desktop-init
[[ -x $init_wrapper ]]
printf 'Runit desktop fixture: Artix native runit, runit-rc, dbus-runit and elogind-runit.\n' \
    > /usr/lib/rynit/compare/runit-desktop-profile.txt
printf 'Services: udevd, system D-Bus, elogind, serial agetty and a bounded readiness probe.\n' \
    >> /usr/lib/rynit/compare/runit-desktop-profile.txt
printf 'Runit selects the disposable rynit-desktop runlevel from the kernel command line.\n' \
    >> /usr/lib/rynit/compare/runit-desktop-profile.txt
printf 'Readiness: runit sv checks, udevadm settle and a system-bus login1 peer ping.\n' \
    >> /usr/lib/rynit/compare/runit-desktop-profile.txt
printf 'No package database transaction or init symlink hook was run; Dinit recovery stays configured.\n' \
    >> /usr/lib/rynit/compare/runit-desktop-profile.txt
cat "$manifest"
cat /etc/runit/sv/agetty-serial/run /etc/runit/sv/agetty-serial/finish
cat /etc/runit/1 /etc/runit/2 /etc/runit/3
cat /usr/lib/rynit/compare/runit-desktop-profile.txt
echo RYNIT_RUNIT_DESKTOP_SETUP_COMPLETE
