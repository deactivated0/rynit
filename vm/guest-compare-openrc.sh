#!/usr/bin/env bash
set -Eeuo pipefail
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
profile=/usr/lib/rynit/compare/openrc
ip link set lo up
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
cache=$(mktemp -d /run/compare-openrc-cache.XXXXXXXX)
chmod 755 "$cache"
cleanup() {
    rm -rf -- "$cache"
    dhcpcd -4 -x "$nic" || true
    gpgconf --homedir /etc/pacman.d/gnupg --kill all || true
}
trap cleanup EXIT
dhcpcd -4 -w -t 20 "$nic"
pacman -S --needed --noconfirm libeinfo
# Keep Dinit's init-rc provider and power commands installed.
url=$(pacman -Sddp --print-format '%l' openrc)
package=$cache/${url##*/}
pacman -Sddw --noconfirm --cachedir "$cache" openrc
if [[ ! -f $package.sig ]]; then
    curl --fail --silent --show-error --location --proto '=https' -o "$package.sig" "$url.sig"
fi
pacman-key --verify "$package.sig" "$package"
sha256sum "$package"
bsdtar -x -f "$package" -C / 'usr/bin/openrc*' 'usr/bin/rc-*' \
    usr/bin/supervise-daemon usr/bin/start-stop-daemon 'usr/lib/librc.so*' \
    usr/lib/openrc etc/init.d/functions.sh
pacman -Q libeinfo
ldd /usr/bin/openrc-init /usr/bin/supervise-daemon | tee "$cache/dependencies"
if grep -q 'not found' "$cache/dependencies"; then exit 1; fi

# The common comparison bootstrap already mounts the system filesystems.
# Empty sysinit and boot levels let the default workload define the same graph.
install -d /etc/init.d /etc/runlevels/{sysinit,boot,compare,compare-shutdown,shutdown}
install -m755 -t /etc/init.d "$profile"/compare-*
printf '%s\n' 'rc_parallel="YES"' 'rc_logger="NO"' 'rc_nocolor="YES"' > /etc/rc.conf
ln -sfn /etc/init.d/compare-getty /etc/runlevels/compare/compare-getty
ln -sfn /etc/init.d/compare-ready /etc/runlevels/compare/compare-ready
ln -sfn /etc/init.d/compare-shutdown /etc/runlevels/compare-shutdown/compare-shutdown
cat > /etc/init.d/compare-root-ro <<'SHUTDOWN'
#!/usr/bin/openrc-run
start() {
    sync &&
    mount -o remount,ro / &&
    echo RYNIT_COMPARE_OPENRC_ROOT_READ_ONLY >/dev/ttyS0
}
SHUTDOWN
chmod 755 /etc/init.d/compare-root-ro
ln -sfn /etc/init.d/compare-root-ro /etc/runlevels/shutdown/compare-root-ro
