#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_LUKS_TEST_FAILED setup-line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(findmnt -n -o SOURCE /) == /dev/vda1 ]]
[[ $(blkid -s LABEL -o value /dev/vdb) == RYNIT_SEED ]]
[[ -b /dev/vdc && $(blockdev --getsize64 /dev/vdc) == 100663296 ]]
[[ -b /dev/vdd && $(blockdev --getsize64 /dev/vdd) == 33554432 ]]
[[ -b /dev/vde && $(blockdev --getsize64 /dev/vde) == 100663296 ]]
if blkid /dev/vdc; then
    echo RYNIT_LUKS_TEST_FAILED scratch-disk-not-empty
    exit 1
fi
if blkid /dev/vdd; then
    echo RYNIT_LUKS_TEST_FAILED encrypted-swap-disk-not-empty
    exit 1
fi
if blkid /dev/vde; then
    echo RYNIT_LUKS_TEST_FAILED linear-stack-disk-not-empty
    exit 1
fi

modprobe dm-crypt
if ! command -v dmsetup >/dev/null; then
    echo RYNIT_LUKS_TEST_FAILED dmsetup-not-installed
    exit 1
fi
linear_backend=module
if ! modprobe dm-linear; then
    if dmsetup targets | awk '$1 == "linear" { found=1 } END { exit !found }'; then
        linear_backend=builtin
    else
        echo RYNIT_LUKS_TEST_FAILED dm-linear-target-unavailable
        exit 1
    fi
fi
if ! dmsetup targets | awk '$1 == "linear" { found=1 } END { exit !found }'; then
    echo RYNIT_LUKS_TEST_FAILED dm-linear-target-unavailable
    exit 1
fi
echo RYNIT_LUKS_LINEAR_TARGET_READY backend="$linear_backend"

if ! command -v cryptsetup >/dev/null; then
    echo RYNIT_LUKS_PROVISION_INSTALLING_CRYPTOSETUP
    nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
    dhcpcd -4 -w -t 20 "$nic"
    pacman -S --needed --noconfirm cryptsetup
    echo RYNIT_LUKS_PROVISION_CRYPTOSETUP_INSTALLED
fi
echo RYNIT_LUKS_PROVISION_TOOLS_READY
install -d -m700 /etc/rynit/lab-keys
key=/etc/rynit/lab-keys/good
bad=/etc/rynit/lab-keys/bad
insecure=/etc/rynit/lab-keys/insecure
umask 077
head -c 32 /dev/urandom > "$key"
head -c 32 /dev/urandom > "$bad"
install -m644 "$key" "$insecure"
umask 022
timeout 10 /usr/bin/udevd --daemon
udevadm control --ping
echo RYNIT_LUKS_PROVISION_DEVICE_MANAGER_READY
timeout 30 cryptsetup luksFormat --type luks2 --batch-mode --pbkdf pbkdf2 --iter-time 60 --key-file "$key" /dev/vdc
echo RYNIT_LUKS_PROVISION_FORMATTED
timeout 20 cryptsetup open --type luks --key-file "$key" /dev/vdc rynit-preparation
echo RYNIT_LUKS_PROVISION_OPENED
mkfs.ext4 -F -q /dev/mapper/rynit-preparation
mkdir -p /run/luks-preparation
mount -t ext4 /dev/mapper/rynit-preparation /run/luks-preparation
printf 'encrypted test data\n' > /run/luks-preparation/verification
umount /run/luks-preparation
timeout 20 cryptsetup close rynit-preparation
uuid=$(cryptsetup luksUUID /dev/vdc)
[[ $uuid =~ ^[0-9a-f-]{36}$ ]]
timeout 30 cryptsetup luksFormat --type luks2 --batch-mode --pbkdf pbkdf2 --iter-time 60 --key-file "$key" /dev/vde
linear_uuid=$(cryptsetup luksUUID /dev/vde)
[[ $linear_uuid =~ ^[0-9a-f-]{36}$ ]]
timeout 20 cryptsetup open --type luks --key-file "$key" /dev/vde rynit-stack-preparation
linear_sectors=$(blockdev --getsz /dev/mapper/rynit-stack-preparation)
[[ $linear_sectors =~ ^[1-9][0-9]*$ ]]
dmsetup create rynit-linear-preparation --uuid RYNIT-LINEAR-PREPARATION \
    --table "0 $linear_sectors linear /dev/mapper/rynit-stack-preparation 0"
mkfs.ext4 -F -q /dev/mapper/rynit-linear-preparation
mkdir -p /run/luks-linear-preparation
mount -t ext4 /dev/mapper/rynit-linear-preparation /run/luks-linear-preparation
printf 'stacked encrypted device-mapper data\n' > /run/luks-linear-preparation/verification
umount /run/luks-linear-preparation
dmsetup remove rynit-linear-preparation
timeout 20 cryptsetup close rynit-stack-preparation
echo RYNIT_LUKS_LINEAR_STACK_PREPARED sectors="$linear_sectors"
timeout 30 cryptsetup luksFormat --type luks2 --batch-mode --pbkdf pbkdf2 --iter-time 60 --key-file "$key" /dev/vdd
swap_uuid=$(cryptsetup luksUUID /dev/vdd)
[[ $swap_uuid =~ ^[0-9a-f-]{36}$ ]]
timeout 20 cryptsetup open --type luks --key-file "$key" /dev/vdd rynit-swap-preparation
mkswap -f /dev/mapper/rynit-swap-preparation
timeout 20 cryptsetup close rynit-swap-preparation
cat > /etc/crypttab <<CONF
rynit-data UUID=$uuid $key luks,noauto
rynit-swap UUID=$swap_uuid $key luks
rynit-linear-base UUID=$linear_uuid $key luks,noauto
rynit-optional /dev/rynit-missing-luks $key luks,nofail
rynit-wrong /dev/vdc $bad luks,noauto
rynit-foreign /dev/vdc $key luks,noauto
rynit-rejected /dev/vdc $insecure luks,noauto
rynit-readonly /dev/vdc $key luks,readonly,noauto
rynit-fault /dev/vdc $key luks,noauto
CONF
cat > /etc/rynit/system/rynit-direct.crypt <<'UNIT'
[Crypt]
What=/dev/vdc
KeyFile=/etc/rynit/lab-keys/good
UNIT
cat > /etc/fstab <<'FSTAB'
/dev/vda1 / ext4 defaults 0 1
/dev/mapper/rynit-data /var/lib/rynit/luks-test ext4 nodev,nosuid 0 0
/dev/mapper/rynit-swap none swap defaults 0 0
FSTAB
install -m755 "$(dirname "$0")/guest-luks-test.sh" /usr/lib/rynit/guest-luks-test
install -m755 "$(dirname "$0")/guest-luks-linear-layer.sh" /usr/lib/rynit/guest-luks-linear-layer
cat > /etc/rynit/system/rynit-linear-layer.service <<'UNIT'
[Unit]
Description=Create a linear device-mapper layer over the test LUKS mapping
Requires=rynit-linear-base.crypt
After=rynit-linear-base.crypt

[Service]
Type=simple
ExecStartPre=/usr/lib/rynit/guest-luks-linear-layer start
ExecStart=/usr/bin/sleep 86400
ExecStopPost=/usr/lib/rynit/guest-luks-linear-layer stop
UNIT
cat > /etc/rynit/system/rynit-linear-stack.mount <<'UNIT'
[Unit]
Description=Filesystem on the stacked LUKS and device-mapper test volume
Requires=rynit-linear-base.crypt rynit-linear-layer.service
After=rynit-linear-base.crypt rynit-linear-layer.service

[Mount]
What=/dev/mapper/rynit-linear-top
Where=/var/lib/rynit/luks-linear-test
Type=ext4
Options=nodev,nosuid
UNIT
install -d -m755 /var/lib/rynit/luks-linear-test
cat > /etc/rynit/system/luks-lab.target <<'UNIT'
[Unit]
Requires=default.target luks-driver.service
Wants=rynit-linear-stack.mount
After=default.target rynit-linear-stack.mount luks-driver.service
UNIT
cat > /etc/rynit/system/luks-driver.service <<'UNIT'
[Unit]
After=default.target rynit-linear-stack.mount
[Service]
ExecStart=/usr/lib/rynit/guest-luks-test
Console=yes
UNIT
rynalyze compile --fstab /etc/fstab --crypttab /etc/crypttab
sync
echo RYNIT_LUKS_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
