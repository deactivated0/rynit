#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_PROVISION_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(cat /sys/class/dmi/id/product_name) == RynitLab ]]
[[ -b /dev/vda && $(lsblk -dn -o TYPE /dev/vda) == disk ]]
[[ $(lsblk -nr -o NAME /dev/vda) == vda ]]
[[ ! -e /dev/vda1 ]] && ! blkid -p /dev/vda
mkdir -p /dev/pts /dev/shm
mountpoint -q /dev/pts || mount -t devpts devpts /dev/pts
ip link set lo up
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
[[ -n $nic ]]
if ! ip -4 route show default | grep -q '^default'; then dhcpcd -4 -w -t 20 "$nic"; fi
printf 'label: dos\nstart=2048, type=83, bootable\n' | sfdisk /dev/vda
udevadm settle --timeout=5 || true
mkfs.ext4 -q -L RYNIT_ARTIX /dev/vda1
mount /dev/vda1 /mnt
printf 'Server = https://mirror1.artixlinux.org/repos/$repo/os/$arch\nServer = https://mirror2.artixlinux.org/repos/$repo/os/$arch\n' > /etc/pacman.d/mirrorlist
sed -i 's/^ParallelDownloads.*/ParallelDownloads = 8/' /etc/pacman.conf
pacman-key --init
pacman-key --populate artix
basestrap /mnt base dinit linux mkinitcpio grub elogind elogind-dinit iptables dhcpcd
uuid=$(blkid -s UUID -o value /dev/vda1)
printf 'UUID=%s / ext4 defaults 0 1\n' "$uuid" > /mnt/etc/fstab
printf 'rynit-lab\n' > /mnt/etc/hostname
printf '127.0.0.1 localhost\n::1 localhost\n127.0.1.1 rynit-lab\n' > /mnt/etc/hosts
printf 'LANG=C.UTF-8\n' > /mnt/etc/locale.conf
ln -sf /usr/share/zoneinfo/UTC /mnt/etc/localtime
artix-chroot /mnt passwd -l root
install -d /mnt/etc/mkinitcpio.conf.d
cat > /mnt/etc/mkinitcpio.conf.d/rynit-lab.conf <<'CONF'
MODULES=(virtio_pci virtio_blk ext4)
HOOKS=(base udev autodetect modconf block filesystems fsck)
CONF
artix-chroot /mnt mkinitcpio -p linux
install -d /mnt/etc/dinit.d/boot.d /mnt/usr/lib/rynit /mnt/boot/grub
cat > /mnt/etc/dinit.d/rynit-recovery-marker <<'CONF'
type = scripted
command = /usr/bin/echo DINIT_RECOVERY_READY
log-type = file
logfile = /dev/console
depends-on = login.target
start-timeout = 2
stop-timeout = 1
CONF
cat > /mnt/etc/dinit.d/rynit-recovery-console <<'CONF'
type = process
command = /usr/bin/agetty --keep-baud 115200 ttyS0 vt220
depends-on = login.target
waits-for = rynit-recovery-marker
restart = true
CONF
ln -s ../rynit-recovery-marker /mnt/etc/dinit.d/boot.d/rynit-recovery-marker
ln -s ../rynit-recovery-console /mnt/etc/dinit.d/boot.d/rynit-recovery-console
artix-chroot /mnt grub-install --target=i386-pc --recheck /dev/vda
cat > /mnt/boot/grub/grub.cfg <<CONF
serial --unit=0 --speed=115200
terminal_input serial
terminal_output serial
set default=0
set timeout=3
menuentry 'Artix Linux (Dinit recovery)' --id dinit {
    search --no-floppy --fs-uuid --set=root $uuid
    linux /boot/vmlinuz-linux root=UUID=$uuid rw console=ttyS0,115200n8 panic=1
    initrd /boot/initramfs-linux.img
}
CONF
sync
umount /mnt
echo RYNIT_PROVISION_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
