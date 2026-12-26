#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_PROVISION_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(findmnt -n -o SOURCE /) == /dev/vda1 && $(blkid -s LABEL -o value /dev/vda1) == RYNIT_ARTIX ]]
[[ $(blkid -s LABEL -o value /dev/vdb) == RYNIT_SEED ]]
[[ -b /dev/vdc && $(lsblk -nr -o NAME /dev/vdc) == vdc ]]
! blkid -p /dev/vdc || exit 1
seed=/run/seed
root=/mnt/arch-compare
printf '9aae9261f3cbbbec396f73ca0173834f0f451e33679ad753f1a80a0dec7eeb0c  %s\n' "$seed/rootfs.tar.zst" | sha256sum -c
printf 'label: dos\nstart=2048, type=83, bootable\n' | sfdisk /dev/vdc
udevadm settle --timeout=5 || true
mkfs.ext4 -q -L RYNIT_ARCH /dev/vdc1
mkdir -p "$root"
mount /dev/vdc1 "$root"
bsdtar -xf "$seed/rootfs.tar.zst" -C "$root" --strip-components 1
grep -qx 'ID=arch' "$root/etc/os-release"
chroot "$root" /usr/bin/pacman -Q systemd iproute2 util-linux glibc
pacman -Q rynit rynit-tools linux
test -x "$root/usr/lib/systemd/systemd"
printf 'LABEL=RYNIT_ARCH / ext4 defaults 0 1\n' > "$root/etc/fstab"
printf 'rynit-lab\n' > "$root/etc/hostname"
printf '127.0.0.1 localhost\n::1 localhost\n127.0.1.1 rynit-lab\n' > "$root/etc/hosts"
printf 'LANG=C.UTF-8\n' > "$root/etc/locale.conf"
ln -sf /usr/share/zoneinfo/UTC "$root/etc/localtime"
printf 'a819a899306a4b809d302cdcfeabe726\n' > "$root/etc/machine-id"
chroot "$root" /usr/bin/passwd -l root
install -d "$root/usr/lib/modules"
cp -a "/usr/lib/modules/$(uname -r)" "$root/usr/lib/modules/"
install -d "$root/etc/rynit/system" "$root/usr/lib/rynit/system" "$root/usr/lib/systemd/system-shutdown"
install -m755 -t "$root/usr/bin" /usr/bin/{rynit,rynctl}
install -m755 -t "$root/usr/lib/rynit" /usr/lib/rynit/rynit-hostname \
    "$seed/compare-boot" "$seed/guest-compare-init.sh"
cp -r "$seed/compare" "$root/usr/lib/rynit/"
install -m644 -t "$root/etc/systemd/system" "$seed/compare/systemd/"*
cat > "$root/usr/lib/systemd/system-shutdown/rynit-compare" <<'SHUTDOWN'
#!/usr/bin/bash
set -Eeuo pipefail
if [[ $1 == poweroff ]]; then
    options=$(findmnt -nro OPTIONS /)
    if [[ ,$options, == *,ro,* ]]; then
        echo RYNIT_COMPARE_SYSTEMD_ROOT_READ_ONLY >/dev/ttyS0
    else
        echo RYNIT_COMPARE_TEST_FAILED systemd-root-writable >/dev/ttyS0
    fi
fi
SHUTDOWN
chmod 755 "$root/usr/lib/systemd/system-shutdown/rynit-compare"
sync
umount "$root"
echo RYNIT_ARCH_COMPARE_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
