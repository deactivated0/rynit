#!/usr/bin/env bash
set -Eeuo pipefail
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
profile=/usr/lib/rynit/compare
ip link set lo up
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
cache=$(mktemp -d /run/compare-s6-cache.XXXXXXXX)
chmod 755 "$cache"
cleanup() {
    rm -rf -- "$cache"
    dhcpcd -4 -x "$nic" || true
    gpgconf --homedir /etc/pacman.d/gnupg --kill all || true
}
trap cleanup EXIT
dhcpcd -4 -w -t 20 "$nic"
# Keep package changes limited to the s6 stack. The comparison uses the
# existing guest kernel and Dinit recovery entry.
pacman -S --needed --noconfirm s6-rc
# Artix's s6-linux-init package ships generic shutdown commands owned by
# Dinit on this image. Use the signed package's namespaced files.
url=$(pacman -Sp --print-format '%l' s6-linux-init)
package=$cache/${url##*/}
pacman -Sw --noconfirm --cachedir "$cache" s6-linux-init
if [[ ! -f $package.sig ]]; then
    curl --fail --silent --show-error --location --proto '=https' -o "$package.sig" "$url.sig"
fi
pacman-key --verify "$package.sig" "$package"
bsdtar -x -f "$package" -C / 'usr/bin/s6-linux-init*' 'usr/lib/libs6_linux_init.so*' 'etc/s6/skel'
sha256sum "$package"
pacman -Q s6-rc s6 execline skalibs
rm -rf -- "$profile/s6-db-v1" "$profile/s6-init"
rm -f -- "$profile/s6-db"
s6-rc-compile "$profile/s6-db-v1" "$profile/s6"
ln -s s6-db-v1 "$profile/s6-db"
s6-linux-init-maker -c "$profile/s6-init" -N -1 -u nobody -p /usr/bin:/usr/sbin \
    -e HOME=/ -e LANG=C.UTF-8 "$profile/s6-init"
cat > "$profile/s6-init/scripts/rc.init" <<'BOOT'
#!/usr/bin/bash
set -Eeuo pipefail
trap 'echo RYNIT_COMPARE_TEST_FAILED s6-boot-line=$LINENO' ERR
profile=/usr/lib/rynit/compare
bundle=compare
for token in $(</proc/cmdline); do
    if [[ $token == rynit.compare_shutdown=1 ]]; then bundle=compare-shutdown; fi
done
s6-rc-init -c "$profile/s6-db" -t 30000 /run/service
s6-rc -u -t 30000 change "$bundle"
BOOT
cat > "$profile/s6-init/scripts/rc.shutdown" <<'SHUTDOWN'
#!/usr/bin/bash
set -Eeuo pipefail
trap 'echo RYNIT_COMPARE_TEST_FAILED s6-shutdown-line=$LINENO' ERR
s6-rc -da -t 30000 change
sync
mount -o remount,ro /
echo RYNIT_COMPARE_S6_ROOT_READ_ONLY >/dev/ttyS0
SHUTDOWN
chmod 755 "$profile/s6-init/scripts/"{rc.init,rc.shutdown}
