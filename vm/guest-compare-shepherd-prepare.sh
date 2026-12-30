#!/usr/bin/env bash
set -Eeuo pipefail
trap 'sync; echo RYNIT_SHEPHERD_PREPARE_FAILED line=$LINENO >/dev/ttyS0' ERR

[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(</etc/os-release) == *'ID=arch'* ]]
[[ $(blkid -s LABEL -o value /dev/vdb) == RYNIT_SEED ]]
[[ $(findmnt -n -o SOURCE /run/rynit-seed) == /dev/vdb ]]

seed=/run/rynit-seed
printf '%s  %s\n' \
    e488c585c8418df6e8f476dca81b72910f337c9cd3608fb467de5260004000d6 \
    "$seed/shepherd-1.0.9.tar.gz" | sha256sum -c -
printf '%s  %s\n' \
    569b742dbab5680a9a0bcd70843787dabb713c0cc02eb7f594767d762f65503e \
    "$seed/fibers-1.3.0.tar.gz" | sha256sum -c -

install -d /etc/pacman.d
printf '%s\n' 'Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch' >/etc/pacman.d/mirrorlist
interface=
for path in /sys/class/net/*; do
    candidate=${path##*/}
    if [[ $candidate != lo ]]; then
        interface=$candidate
        break
    fi
done
[[ -n $interface ]]
ip link set "$interface" up
ip address replace 10.0.2.15/24 dev "$interface"
ip route replace default via 10.0.2.2 dev "$interface"
printf '%s\n' 'nameserver 10.0.2.3' 'options timeout:2 attempts:2' >/etc/resolv.conf.rynit
mv -f /etc/resolv.conf.rynit /etc/resolv.conf
if [[ ! -s /etc/pacman.d/gnupg/pubring.kbx ]]; then
    pacman-key --init
    pacman-key --populate archlinux
fi
pacman -Sy --noconfirm
pacman -S --needed --noconfirm base-devel guile
cc1=$(gcc -print-prog-name=cc1)
if [[ $cc1 != /* ]]; then
    cc1=/usr/bin/$cc1
fi
compiler_dir=$(dirname "$(realpath "$cc1")")
export COMPILER_PATH="$compiler_dir:/usr/bin${COMPILER_PATH:+:$COMPILER_PATH}"
if [[ $(gcc -print-file-name=crtbeginS.o) != /* ]]; then
    export GCC_EXEC_PREFIX="$(dirname "$(dirname "$compiler_dir")")/"
fi
export PATH=/usr/bin:/usr/sbin:/bin:/sbin
export CC=/usr/bin/gcc
export LDFLAGS="${LDFLAGS:+$LDFLAGS }-B/usr/bin"
[[ -x /usr/bin/ld ]]
printf 'int main(void){return 0;}\n' | /usr/bin/gcc -B/usr/bin -x c -o /run/rynit-shepherd-link-probe -
rm -f /run/rynit-shepherd-link-probe

build=/var/tmp/rynit-shepherd-build
rm -rf "$build"
mkdir -p "$build"
tar -xzf "$seed/fibers-1.3.0.tar.gz" -C "$build"
tar -xzf "$seed/shepherd-1.0.9.tar.gz" -C "$build"
[[ -s "$build/fibers-1.3.0/fibers/io-wakeup.scm" ]]
[[ -s "$build/shepherd-1.0.9/modules/shepherd.scm" ]]
(
    cd "$build/fibers-1.3.0"
    ./configure --prefix=/usr
    make -j2
    make install
)
(
    cd "$build/shepherd-1.0.9"
    ./configure --prefix=/usr --disable-nls
    make -j2
    [[ -s modules/shepherd.go ]]
    make install
)
# Some guest install runs reported success while leaving the Scheme modules empty.
# Copy the built module trees explicitly and verify them before invoking Shepherd.
while IFS= read -r -d '' module; do
    relative=${module#"$build/shepherd-1.0.9/modules/"}
    install -D -m644 "$module" "/usr/share/guile/site/3.0/$relative"
done < <(find "$build/shepherd-1.0.9/modules" -type f -name '*.scm' -print0)
while IFS= read -r -d '' module; do
    relative=${module#"$build/shepherd-1.0.9/modules/"}
    install -D -m644 "$module" "/usr/lib/guile/3.0/site-ccache/$relative"
done < <(find "$build/shepherd-1.0.9/modules" -type f -name '*.go' -print0)
[[ -s /usr/share/guile/site/3.0/shepherd.scm ]]
[[ -s /usr/lib/guile/3.0/site-ccache/shepherd.go ]]
if ! shepherd_version=$(/usr/bin/shepherd --version 2>&1); then
    printf 'Shepherd version check failed:\n%s\n' "$shepherd_version" >&2
    false
fi
[[ ${shepherd_version%%$'\n'*} == *'1.0.9'* ]]

install -d /usr/lib/rynit/shepherd /var/lib/rynit /run/shepherd
rm -rf /usr/lib/rynit/compare
cp -a --no-preserve=ownership "$seed/compare" /usr/lib/rynit/compare
install -m755 "$seed/compare-boot" /usr/lib/rynit/compare-boot
install -m755 "$seed/guest-compare-init.sh" /usr/lib/rynit/guest-compare-init.sh
install -m755 -t /usr/lib/rynit/shepherd \
    "$seed/compare/shepherd/worker" "$seed/compare/shepherd/init.sh"
install -m644 "$seed/compare/shepherd/init.scm" /etc/shepherd.scm
install -m755 "$seed/compare/shepherd/init.sh" /usr/lib/rynit/guest-compare-shepherd-init.sh
printf '%s\n' 'GNU Shepherd 1.0.9' >/var/lib/rynit/benchmark-shepherd-version
printf '%s\n' 'Guile Fibers 1.3.0' >/var/lib/rynit/benchmark-shepherd-fibers-version
sync
printf '\nRYNIT_SHEPHERD_FIXTURE_PREPARED shepherd=1.0.9 fibers=1.3.0\n' >/dev/ttyS0
exec /usr/bin/systemctl --force --force poweroff
