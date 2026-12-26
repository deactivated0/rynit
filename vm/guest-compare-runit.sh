#!/usr/bin/env bash
set -Eeuo pipefail
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
profile=/usr/lib/rynit/compare/runit
ip link set lo up
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
cache=$(mktemp -d /run/compare-runit-cache.XXXXXXXX)
chmod 755 "$cache"
cleanup() {
    rm -rf -- "$cache"
    dhcpcd -4 -x "$nic" || true
    gpgconf --homedir /etc/pacman.d/gnupg --kill all || true
}
trap cleanup EXIT
dhcpcd -4 -w -t 20 "$nic"
url=$(pacman -Sddp --print-format '%l' runit)
package=$cache/${url##*/}
pacman -Sddw --noconfirm --cachedir "$cache" runit
if [[ ! -f $package.sig ]]; then
    curl --fail --silent --show-error --location --proto '=https' -o "$package.sig" "$url.sig"
fi
pacman-key --verify "$package.sig" "$package"
sha256sum "$package"
bsdtar -x -f "$package" -C / usr/bin/runit usr/bin/runit-init usr/bin/runsvdir usr/bin/runsv usr/bin/sv \
    etc/runit/reboot etc/runit/stopit

# Stage the scan directories at deployment, as Artix does with runlevels.
# Only the selected symlink and the mutable supervisor state live in /run.
mkdir -p "$profile"/runlevels/{console,shutdown}
for service in "$profile"/services/*; do
    name=${service##*/}
    ln -sfn "/run/rynit-compare/supervise/$name" "$service/supervise"
    ln -sfn "$service" "$profile/runlevels/shutdown/$name"
    if [[ $name != shutdown ]]; then
        ln -sfn "$service" "$profile/runlevels/console/$name"
    fi
done
install -m755 "$profile/stages/2" /etc/runit/2
cat > /etc/runit/1 <<'STAGE1'
#!/usr/bin/bash
set -Eeuo pipefail
trap 'echo RYNIT_COMPARE_TEST_FAILED runit-stage1-line=$LINENO; exit 100' ERR
runtime=/run/rynit-compare
profile=/usr/lib/rynit/compare/runit
mkdir -p /run/runit "$runtime/ready" "$runtime/supervise"
install -m000 /dev/null /run/runit/reboot
install -m000 /dev/null /run/runit/stopit
runlevel=console
case " $(</proc/cmdline) " in
    *" rynit.compare_shutdown=1 "*) runlevel=shutdown ;;
esac
for service in "$profile/runlevels/$runlevel/"*; do
    mkdir "$runtime/supervise/${service##*/}"
done
ln -s "$profile/runlevels/$runlevel" "$runtime/services"
STAGE1
cat > /etc/runit/3 <<'STAGE3'
#!/usr/bin/bash
set -Eeuo pipefail
trap 'echo RYNIT_COMPARE_TEST_FAILED runit-stage3-line=$LINENO' ERR
runtime=/run/rynit-compare
services=("$runtime"/services/*)
sv -w 10 force-stop "${services[@]}"
sv -w 10 force-shutdown "${services[@]}"
sync
mount -o remount,ro /
echo RYNIT_COMPARE_RUNIT_ROOT_READ_ONLY >/dev/ttyS0
STAGE3
chmod 755 /etc/runit/{1,3}
