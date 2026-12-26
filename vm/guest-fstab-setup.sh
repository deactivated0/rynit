#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_FSTAB_TEST_FAILED setup-line=$LINENO' ERR
[[ $$ == 1 && $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(findmnt -n -o SOURCE /) == /dev/vda1 ]]
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
[[ -n $nic ]]
dhcpcd -4 -w -t 20 "$nic"
pacman -S --needed --noconfirm networkmanager nfs-utils
install -d -m700 /etc/NetworkManager/system-connections
cat > /etc/NetworkManager/system-connections/rynit-lab-virtio.nmconnection <<CONF
[connection]
id=rynit-lab-virtio
uuid=cc280c45-bf50-487d-a242-46ce39eda859
type=ethernet
interface-name=$nic
autoconnect=true
autoconnect-priority=999

[ethernet]

[ipv4]
method=auto
may-fail=false

[ipv6]
method=disabled
CONF
chmod 600 /etc/NetworkManager/system-connections/rynit-lab-virtio.nmconnection
[[ -b /dev/vdb && $(blockdev --getsize64 /dev/vdb) == 67108864 ]]
[[ -b /dev/vdc && $(blockdev --getsize64 /dev/vdc) == 33554432 ]]
[[ -b /dev/vdd && $(blockdev --getsize64 /dev/vdd) == 33554432 ]]
if blkid /dev/vdb || blkid /dev/vdc || blkid /dev/vdd; then
    echo RYNIT_FSTAB_TEST_FAILED scratch-disk-not-empty
    exit 1
fi
mkfs.ext4 -q -F /dev/vdb
mkfs.ext4 -q -F /dev/vdd
mkswap --uuid 01234567-89ab-cdef-0123-456789abcdef --label 'rynit swap' /dev/vdc
install -d /run/fstab-scratch
mount /dev/vdb /run/fstab-scratch
for name in automatic manual; do
    file=/run/fstab-scratch/$name.swapfile
    (umask 077; dd if=/dev/zero of="$file" bs=1M count=8 status=none)
    mkswap "$file"
done
umount /run/fstab-scratch
tune2fs -E force_fsck /dev/vdb >/dev/null
tune2fs -E force_fsck /dev/vdd >/dev/null
install -d -m755 /run/fstab-lab/remote
cat > /etc/rynit/system/network-online.target <<'UNIT'
[Unit]
Description=Network ready for remote filesystems
Requires=networkmanager-online.service
UNIT
cat >/etc/fstab <<'FSTAB'
/dev/vda1 / ext4 defaults 0 1
/dev/vdb /run/fstab-lab/disk ext4 nosuid,nodev 0 2
/dev/vdd /run/fstab-lab/early ext4 defaults 0 1
/run/fstab-lab/disk/automatic.swapfile none swap defaults,pri=40 0 0
/run/fstab-lab/disk/manual.swapfile none swap noauto,pri=20 0 0
/dev/vdc none swap noauto,pri=30 0 0
UUID=01234567-89ab-cdef-0123-456789abcdef none swap noauto,pri=31 0 0
LABEL=rynit\040swap none swap noauto,pri=32 0 0
/dev/rynit-missing-swap none swap nofail 0 0
tmpfs /run/fstab-lab/disk/child tmpfs nodev,size=1m 0 0
tmpfs /run/fstab-lab/manual tmpfs noauto,size=1m 0 0
tmpfs /run/fstab-lab/lazy\040store tmpfs noauto,x-rynit.automount,size=1m 0 0
/dev/rynit-absent /run/fstab-lab/absent ext4 defaults,nofail 0 0
127.0.0.1:/ /run/fstab-lab/remote nfs4 rw,nofail,vers=4.2,timeo=1,retrans=1 0 0
FSTAB
exec /usr/bin/rynit
