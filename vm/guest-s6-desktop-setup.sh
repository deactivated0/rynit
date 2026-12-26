#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_S6_DESKTOP_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
profile=/usr/lib/rynit/compare
[[ -x $profile/s6-init/bin/init && -x /usr/bin/s6-rc-compile ]]

ip link set lo up
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
[[ -n $nic ]]
cache=$(mktemp -d /run/rynit-s6-desktop.XXXXXXXX)
chmod 755 "$cache"
cleanup() {
    dhcpcd -4 -x "$nic" >/dev/null 2>&1 || true
    gpgconf --homedir /etc/pacman.d/gnupg --kill all >/dev/null 2>&1 || true
    rm -rf -- "$cache"
}
trap cleanup EXIT
dhcpcd -4 -w -t 20 "$nic"

# These are Artix's native s6 service definitions. Extract only from the
# signature-verified archives; do not install their competing init provider
# or alter the Dinit recovery entry.
pacman -Sw --noconfirm --cachedir "$cache" dbus-s6 elogind-s6 s6-scripts
manifest=/var/lib/rynit-lab/s6-desktop-packages.txt
install -d -m755 "${manifest%/*}"
: > "$manifest"
for archive in "$cache"/*.pkg.tar.zst; do
    [[ -f $archive ]]
    package_info=$(pacman -Qp "$archive")
    package_name=${package_info%% *}
    case "$package_name" in
        dbus-s6|elogind-s6|s6-scripts) ;;
        *) continue ;;
    esac
    if [[ ! -f $archive.sig ]]; then
        url=$(pacman -Sp --print-format '%l' "$package_name")
        curl --fail --silent --show-error --location --proto '=https' \
            -o "$archive.sig" "$url.sig"
    fi
    pacman-key --verify "$archive.sig" "$archive"
    printf '%s %s\n' "$package_info" "$(sha256sum "$archive" | awk '{print $1}')" >> "$manifest"
    bsdtar -x -f "$archive" -C /
done

# The headless comparison has no persistent /dev tmpfiles to create: devtmpfs
# is already populated by the shared Artix initramfs. Preserve and record the
# native provider script before using the equivalent no-op setup step.
adapter_dir=$profile/s6-desktop-adapters
install -d -m755 "$adapter_dir"
cp -f /etc/s6/sv/tmpfiles-dev/up "$adapter_dir/tmpfiles-dev.up.native"
cat > /etc/s6/sv/tmpfiles-dev/up <<'SERVICE'
#!/bin/execlineb -P
exec /usr/bin/true
SERVICE
chmod 755 /etc/s6/sv/tmpfiles-dev/up

# Artix ships each server and logger longrun separately. s6-rc-compile creates
# the native dbus and udevd pipeline bundles from those service pairs.
extra=$profile/s6-desktop-extra
rm -rf -- "$extra"
mkdir -p "$extra"
native=$profile/s6-desktop-native
rm -rf -- "$native"
mkdir -p "$native"
for service in dbus-log dbus-srv elogind logind mount mount-cgroups mount-devfs \
    mount-procfs mount-sysfs mount-tmpfs remount-root hostname net-lo \
    tmpfiles-dev kmod-static-nodes udev udevadm udevd-log udevd-srv ttyS; do
    [[ -e /etc/s6/sv/$service ]]
    cp -a "/etc/s6/sv/$service" "$native/$service"
done
make_bundle() {
    local name=$1 service directory
    shift
    directory=$extra/$name
    mkdir -p "$directory/contents.d"
    printf 'bundle\n' > "$directory/type"
    for service in "$@"; do : > "$directory/contents.d/$service"; done
}
make_bundle rynit-desktop-system mount udev hostname net-lo
make_bundle rynit-desktop-login rynit-desktop-ready ttyS

mount_filesystems=$extra/mount-filesystems
mkdir -p "$mount_filesystems/dependencies.d"
printf 'oneshot\n' > "$mount_filesystems/type"
printf '30000\n' > "$mount_filesystems/timeout-up"
: > "$mount_filesystems/dependencies.d/mount-procfs"
: > "$mount_filesystems/dependencies.d/mount-sysfs"
cat > "$mount_filesystems/up" <<'SERVICE'
#!/bin/execlineb -P
exec mount -a
SERVICE
chmod 755 "$mount_filesystems/up"

ready=$extra/rynit-desktop-ready
mkdir -p "$ready/dependencies.d"
printf 'oneshot\n' > "$ready/type"
printf '30000\n' > "$ready/timeout-up"
: > "$ready/dependencies.d/rynit-desktop-system"
: > "$ready/dependencies.d/logind"
cat > "$profile/s6-desktop-ready" <<'SERVICE'
#!/usr/bin/bash
set -Eeuo pipefail
printf '%s\n' RYNIT_S6_DESKTOP_SYSTEM_READY > /dev/ttyS0
SERVICE
chmod 755 "$profile/s6-desktop-ready"
cat > "$ready/up" <<'SERVICE'
#!/bin/execlineb -P
exec /usr/bin/bash /usr/lib/rynit/compare/s6-desktop-ready
SERVICE
chmod 755 "$ready/up"

[[ -d /etc/s6/sv/ttyS/dependencies.d ]]
: > /etc/s6/sv/ttyS/dependencies.d/rynit-desktop-ready
cat > /etc/s6/config/ttyS.conf <<'CONFIG'
GETTY="agetty"
SPAWN="yes"
ARGS=""
TTY="ttyS0"
BAUD_RATE="115200"
CONFIG

rm -rf -- "$profile/s6-desktop-db-v1"
s6-rc-compile -v 2 "$profile/s6-desktop-db-v1" "$native" "$extra"
ln -sfn s6-desktop-db-v1 "$profile/s6-desktop-db"

cat > "$profile/s6-init/scripts/rc.init" <<'BOOT'
#!/usr/bin/bash
set -Eeuo pipefail
trap 'echo RYNIT_S6_DESKTOP_INIT_FAILED stage=rc-init line=$LINENO' ERR
profile=/usr/lib/rynit/compare
s6-rc-init -c "$profile/s6-desktop-db" -t 30000 /run/service
s6-rc -u -t 60000 change rynit-desktop-login
BOOT
chmod 755 "$profile/s6-init/scripts/rc.init"

cat > "$profile/s6-desktop-profile.txt" <<'INFO'
Supervisor: Artix s6-linux-init and s6-rc, selected only by a disposable QEMU kernel command line.
Native, signature-verified service definitions: s6-scripts, dbus-s6, elogind-s6.
Native services started: Artix mount bundle, udev bundle, hostname, loopback, D-Bus server, elogind, and serial getty.
Benchmark adapters: the separately packaged mount-filesystems provider runs mount -a after the shared Artix initramfs has mounted root; tmpfiles-dev runs no-op because initramfs already populated devtmpfs. The original tmpfiles-dev script is retained in s6-desktop-adapters.
Native s6-rc pipelines expose the dbus and udevd bundles consumed by Artix dependencies.
Network-detection is not in this offline headless desktop workload.
Dinit recovery remains configured as before; no system packages were installed or removed by this setup.
INFO
cat "$manifest"
cat "$profile/s6-desktop-profile.txt"
echo RYNIT_S6_DESKTOP_SETUP_COMPLETE
