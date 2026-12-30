#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_FINIT_PREPARE_FAILED line=$LINENO >/dev/ttyS0' ERR

[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(</etc/os-release) == *'ID=arch'* ]]
[[ $(blkid -s LABEL -o value /dev/vdb) == RYNIT_SEED ]]
[[ $(findmnt -n -o SOURCE /run/rynit-seed) == /dev/vdb ]]

seed=/run/rynit-seed
printf '%s  %s\n' \
    ca8b489a0ed99c17c0288e9e65e325a8f14af3734dfecf58f516c0a6f884e903 \
    "$seed/finit-4.17.tar.gz" | sha256sum -c -
printf '%s  %s\n' \
    0550ac5670836db85569786e00860d1d6999df8f74005307c290371c990e1dbd \
    "$seed/libite-2.6.2.tar.xz" | sha256sum -c -
printf '%s  %s\n' \
    1d171c572ca48ddd6763f76c54e77d021d4ca7beb007610f7c1fec903511977b \
    "$seed/libuev-2.4.1.tar.xz" | sha256sum -c -

configure_guest_network() {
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
}
configure_guest_network

if ! command -v gcc >/dev/null || ! command -v make >/dev/null || ! command -v pkg-config >/dev/null \
    || ! command -v cargo >/dev/null || ! command -v rustc >/dev/null; then
    if [[ ! -s /etc/pacman.d/gnupg/pubring.kbx ]]; then
        pacman-key --init
        pacman-key --populate archlinux
    fi
    pacman -Sy --noconfirm
    pacman -S --needed --noconfirm base-devel rust
fi

cc1=$(gcc -print-prog-name=cc1)
if [[ $cc1 != /* ]]; then
    cc1=/usr/bin/$cc1
fi
compiler_dir=$(dirname "$(realpath "$cc1")")
export COMPILER_PATH="$compiler_dir:/usr/bin${COMPILER_PATH:+:$COMPILER_PATH}"
if [[ $(gcc -print-file-name=crtbeginS.o) != /* ]]; then
    export GCC_EXEC_PREFIX="$(dirname "$(dirname "$compiler_dir")")/"
fi

build=/var/tmp/rynit-finit-build
mkdir -p "$build"
source=/var/tmp/rynit-finit-source
rm -rf "$source"
cp -a "$seed/rynit-source" "$source"
export CARGO_HOME=/var/tmp/rynit-cargo-home
export CARGO_BUILD_JOBS=2
export CC=/usr/bin/gcc
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=/usr/bin/gcc
cargo build --locked --release --manifest-path "$source/Cargo.toml" \
    --package rynit --example compare-boot --target-dir "$build/target"
export CC='/usr/bin/gcc -B/usr/bin/'
tar -xJf "$seed/libite-2.6.2.tar.xz" -C "$build"
tar -xJf "$seed/libuev-2.4.1.tar.xz" -C "$build"
tar -xzf "$seed/finit-4.17.tar.gz" -C "$build"
(
    cd "$build/libite-2.6.2"
    ./configure --prefix=/usr --libdir=/usr/lib
    make -j2
    make install
)
(
    cd "$build/libuev-2.4.1"
    ./configure --prefix=/usr --libdir=/usr/lib
    make -j2
    make install
)
ldconfig
(
    cd "$build/finit-4.17"
    ./configure --prefix=/usr --libdir=/usr/lib --sysconfdir=/etc \
        --localstatedir=/var --with-config=/etc/finit.conf \
        --disable-all-plugins --enable-hook-scripts-plugin --disable-libcap --disable-doc \
        --disable-contrib --disable-rescue --with-libsystemd=no
    make -j2
    make install
)
[[ -x /usr/sbin/finit ]]
[[ $(/usr/sbin/finit -v 2>&1) == *'4.17'* ]]

install -d /usr/lib/rynit /var/lib/rynit
rm -rf /usr/lib/rynit/compare
# Seed files retain the unprivileged host user's IDs. Service definitions
# installed into the guest must instead be owned by guest root.
cp -a --no-preserve=ownership "$seed/compare" /usr/lib/rynit/compare
install -m755 "$build/target/release/examples/compare-boot" /usr/lib/rynit/compare-boot
install -m755 "$seed/guest-compare-init.sh" /usr/lib/rynit/guest-compare-init.sh
install -m644 "$seed/compare/finit/finit.conf" /etc/finit.conf
install -D -m755 "$seed/compare/finit/root-read-only" /usr/libexec/finit/hook/sys/down/rynit-verify-root
bash "$seed/guest-compare-finit-tmpfiles.sh"
printf '%s\n' 'Finit 4.17' >/var/lib/rynit/benchmark-finit-version
printf '%s\n' 'libite 2.6.2' >/var/lib/rynit/benchmark-finit-libite-version
printf '%s\n' 'libuev 2.4.1' >/var/lib/rynit/benchmark-finit-libuev-version
sync
printf '\nRYNIT_FINIT_FIXTURE_PREPARED finit=4.17 libite=2.6.2 libuev=2.4.1\n' >/dev/ttyS0
exec /usr/bin/systemctl --force --force poweroff
