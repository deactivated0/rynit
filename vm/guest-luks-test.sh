#!/usr/bin/env bash
set -Eeuo pipefail
trap 'status=$?; line=$LINENO; echo RYNIT_LUKS_DIAGNOSTICS_BEGIN line=$line status=$status; for unit in rynit-linear-base.crypt rynit-linear-layer.service rynit-linear-stack.mount; do echo "RYNIT_LUKS_DIAGNOSTIC unit=$unit"; rynctl status "$unit" || true; rynlog -u "$unit" || true; done; echo RYNIT_LUKS_TEST_FAILED line=$line status=$status; exit "$status"' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
[[ -b /dev/vdc && $(blockdev --getsize64 /dev/vdc) == 100663296 ]]
key=/etc/rynit/lab-keys/good
data=/var/lib/rynit/luks-test
linear_data=/var/lib/rynit/luks-linear-test
mount_unit=$(rynctl list-unit-files --type=mount | awk '$1 ~ /^fstab-luks-test-/ {print $1}')
[[ -n $mount_unit ]]
linear_mount_unit=rynit-linear-stack.mount
swap_unit=$(rynctl list-unit-files --type=swap | awk '$1 ~ /^fstab-rynit-swap-[[:xdigit:]]+\.swap$/ {print $1}')
[[ -n $swap_unit ]]
rynctl --quiet is-active rynit-data.crypt
rynctl --quiet is-active rynit-swap.crypt
rynctl --quiet is-active rynit-linear-base.crypt
rynctl --quiet is-active rynit-linear-layer.service
rynctl --quiet is-active "$linear_mount_unit"
[[ $(<"$data/verification") == 'encrypted test data' ]]
[[ $(<"$linear_data/verification") == 'stacked encrypted device-mapper data' ]]
rynctl --quiet is-failed rynit-optional.crypt
[[ ! -e /dev/mapper/rynit-optional ]]
[[ -r /proc/pressure/cpu && -r /proc/pressure/memory ]]
grep -q '^some ' /proc/pressure/cpu
grep -q '^some ' /proc/pressure/memory
grep -q '^full ' /proc/pressure/memory
echo RYNIT_PSI_READERS_PRESENT cpu=1 memory=1
[[ $(rynctl list-dependencies "$mount_unit") == *rynit-data.crypt* ]]
[[ $(rynctl list-dependencies "$linear_mount_unit") == *rynit-linear-base.crypt* ]]
[[ $(rynctl list-dependencies "$linear_mount_unit") == *rynit-linear-layer.service* ]]
[[ $(rynctl list-dependencies "$swap_unit") == *rynit-swap.crypt* ]]
[[ $(rynctl show "$swap_unit") == *$'SwapActive=1'* ]]
swap_device=$(readlink -f /dev/mapper/rynit-swap)
grep -Fq "$swap_device" /proc/swaps
echo RYNIT_ENCRYPTED_SWAP_BOOT_ORDER_VERIFIED
echo RYNIT_LUKS_BOOT_ORDER_VERIFIED

# Adding an enabled unit also validates a graph with the generated
# device-mapper helper. Restore the previous boot settings before re-exec.
rynctl enable rynit-linear-layer.service
rynctl is-enabled --quiet rynit-linear-layer.service
rynctl disable rynit-linear-layer.service
echo RYNIT_LUKS_ENABLE_VERIFIED

# Exercise handoff with a mounted LUKS filesystem, an independent active LUKS
# mapping, and active swap. PID 1 validates every kernel identity before and
# after exec; none of the storage resources may be restarted or detached.
pid1_starttime() {
    sed 's/^.*) //' /proc/1/stat | awk '{print $20}'
}

dm_identity() {
    dmsetup info -c --noheadings -o name,uuid,major,minor "$1" | xargs
}

mount_identity() {
    rynctl show "$1" |
        awk -F= '$1 == "MountID" { print $2; found=1; exit } END { if (!found) exit 1 }'
}

pid1_before=$(pid1_starttime)
data_device_before=$(stat -c '%t:%T' /dev/mapper/rynit-data)
swap_device_before=$(stat -c '%t:%T' /dev/mapper/rynit-swap)
linear_crypt_before=$(dm_identity rynit-linear-base)
linear_top_before=$(dm_identity rynit-linear-top)
linear_table_before=$(dmsetup table rynit-linear-top)
linear_deps_before=$(dmsetup deps rynit-linear-top)
linear_mount_before=$(mount_identity "$linear_mount_unit")
linear_logs_before=$(rynlog -u rynit-linear-layer.service)
[[ $linear_logs_before == *RYNIT_DM_LINEAR_LAYER_READY* ]]
rynctl daemon-reexec
[[ $(pid1_starttime) == "$pid1_before" ]]
[[ $(stat -c '%t:%T' /dev/mapper/rynit-data) == "$data_device_before" ]]
[[ $(stat -c '%t:%T' /dev/mapper/rynit-swap) == "$swap_device_before" ]]
[[ $(readlink -f /dev/mapper/rynit-swap) == "$swap_device" ]]
[[ $(dm_identity rynit-linear-base) == "$linear_crypt_before" ]]
[[ $(dm_identity rynit-linear-top) == "$linear_top_before" ]]
[[ $(dmsetup table rynit-linear-top) == "$linear_table_before" ]]
[[ $(dmsetup deps rynit-linear-top) == "$linear_deps_before" ]]
[[ $(mount_identity "$linear_mount_unit") == "$linear_mount_before" ]]
[[ $(rynlog -u rynit-linear-layer.service) == "$linear_logs_before" ]]
rynctl --quiet is-active rynit-data.crypt
rynctl --quiet is-active rynit-swap.crypt
rynctl --quiet is-active rynit-linear-base.crypt
rynctl --quiet is-active rynit-linear-layer.service
rynctl --quiet is-active "$mount_unit"
rynctl --quiet is-active "$linear_mount_unit"
[[ $(rynctl show "$swap_unit") == *$'SwapActive=1'* ]]
grep -Fq "$swap_device" /proc/swaps
[[ $(<"$data/verification") == 'encrypted test data' ]]
[[ $(<"$linear_data/verification") == 'stacked encrypted device-mapper data' ]]
echo RYNIT_REEXEC_STORAGE_SUCCESS pid1_same=1 crypt_mappings_same=1 swap_active=1 mounted_data_same=1
echo RYNIT_REEXEC_DM_STACK_SUCCESS pid1_same=1 crypt_mapping_same=1 linear_mapping_same=1 mount_same=1 service_same=1 log_same=1 data_same=1
echo RYNIT_REEXEC_ADAPTIVE_PRESSURE_SUCCESS cpu_reader=1 memory_reader=1

printf 'verified remount persistence\n' > "$data/remount"
rynctl stop rynit-data.crypt
[[ ! -e /dev/mapper/rynit-data && ! -e $data/remount ]]
rynctl start "$mount_unit"
[[ $(<"$data/remount") == 'verified remount persistence' ]]
echo RYNIT_LUKS_RESTART_VERIFIED
rynctl stop "$mount_unit"
rynctl stop rynit-data.crypt

if rynctl start rynit-wrong.crypt; then
    echo RYNIT_LUKS_TEST_FAILED accepted-wrong-key
    exit 1
fi
[[ $(rynlog -u rynit-wrong.crypt) == *'No key available with this passphrase'* ]]
[[ ! -e /dev/mapper/rynit-wrong ]]

cryptsetup open --type luks --key-file "$key" /dev/vdc rynit-foreign
if rynctl start rynit-foreign.crypt; then
    echo RYNIT_LUKS_TEST_FAILED adopted-foreign-mapper
    exit 1
fi
[[ -b /dev/mapper/rynit-foreign ]]
cryptsetup close rynit-foreign
if rynctl start rynit-rejected.crypt; then
    echo RYNIT_LUKS_TEST_FAILED accepted-insecure-key
    exit 1
fi
[[ ! -e /dev/mapper/rynit-rejected ]]
rynctl start rynit-readonly.crypt
[[ $(blockdev --getro /dev/mapper/rynit-readonly) == 1 ]]
rynctl stop rynit-readonly.crypt
echo RYNIT_LUKS_OWNERSHIP_AND_KEY_PERMISSIONS_VERIFIED

# Simulate a worker failure after a real mapping became active. Only this
# throwaway guest's mount namespace gets the fault-injection wrapper.
mkdir -m700 /run/luks-fault
install -m755 /usr/bin/cryptsetup /run/luks-fault/original
cat > /run/luks-fault/wrapper <<'SCRIPT'
#!/usr/bin/bash
set -e
[[ $(</sys/class/dmi/id/product_name) == RynitLab ]]
/run/luks-fault/original "$@"
if [[ $1 == open && ${*: -1} == rynit-fault ]]; then
    [[ -b /dev/mapper/rynit-fault ]]
    echo RYNIT_LUKS_FAULT_AFTER_CREATE >&2
    exit 1
fi
SCRIPT
chmod 755 /run/luks-fault/wrapper
mount --bind /run/luks-fault/wrapper /usr/bin/cryptsetup
if rynctl start rynit-fault.crypt; then
    echo RYNIT_LUKS_TEST_FAILED expected-interrupted-open
    exit 1
fi
for attempt in {1..100}; do
    if rynctl --quiet is-failed rynit-fault.crypt; then
        break
    fi
    sleep 0.02
done
rynctl --quiet is-failed rynit-fault.crypt
message=$(rynlog -u rynit-fault.crypt)
if [[ $message != *RYNIT_LUKS_FAULT_AFTER_CREATE* || -e /dev/mapper/rynit-fault ]]; then
    printf '%s\n' "$message"
    echo RYNIT_LUKS_TEST_FAILED partial-open-cleanup
    exit 1
fi
umount /usr/bin/cryptsetup
echo RYNIT_LUKS_PARTIAL_OPEN_CLEANUP_VERIFIED
rynctl start "$mount_unit"

# Invalidate the crypttab provenance and confirm a reload cannot replace the
# live graph when the changed configuration is invalid.
cp /etc/crypttab /run/luks-fault/crypttab
printf 'invalid\n' >> /etc/crypttab
if reload_error=$(rynctl daemon-reload 2>&1); then
    echo RYNIT_LUKS_TEST_FAILED invalid-crypttab-reload
    exit 1
fi
if [[ $reload_error != *'/etc/crypttab:'* ||
      $reload_error != *'expected LUKS name, device and key file'* ]]; then
    printf '%s\n' "$reload_error"
    echo RYNIT_LUKS_TEST_FAILED invalid-crypttab-error-not-reported
    exit 1
fi
echo RYNIT_LUKS_INVALID_RELOAD_REJECTED reason=crypttab-validation
[[ $(<"$data/verification") == 'encrypted test data' ]]
cp /run/luks-fault/crypttab /etc/crypttab
rynctl daemon-reload
rynctl stop "$mount_unit"
rynctl stop rynit-data.crypt
[[ ! -e /dev/mapper/rynit-data ]]
! grep -Fq "$swap_device" /proc/swaps

# Exercise removal and re-discovery after every consumer and mapping is closed.
rynctl stop "$swap_unit"
rynctl stop rynit-swap.crypt
[[ ! -e /dev/mapper/rynit-swap ]]
rynctl stop "$linear_mount_unit"
rynctl stop rynit-linear-layer.service
[[ ! -e /dev/mapper/rynit-linear-top ]]
rynctl stop rynit-linear-base.crypt
[[ ! -e /dev/mapper/rynit-linear-base ]]
virtio_driver=/sys/bus/virtio/drivers/virtio_blk
virtio_ids=()
for disk in vdc vdd vde; do
    virtio=$(basename "$(readlink -f "/sys/block/$disk/device")")
    virtio_ids+=("$virtio")
    printf '%s\n' "$virtio" > "$virtio_driver/unbind"
    for attempt in {1..100}; do
        [[ ! -e "/sys/block/$disk" ]] && break
        sleep 0.02
    done
    [[ ! -e "/sys/block/$disk" ]]
done
udevadm settle --timeout=10
if rynctl start "$mount_unit"; then
    echo RYNIT_LUKS_TEST_FAILED mounted-with-device-removed
    exit 1
fi
if rynctl start rynit-swap.crypt; then
    echo RYNIT_LUKS_TEST_FAILED unlocked-with-swap-device-removed
    exit 1
fi
if rynctl start "$linear_mount_unit"; then
    echo RYNIT_LUKS_TEST_FAILED mounted-linear-stack-with-device-removed
    exit 1
fi
rynctl --quiet is-failed rynit-data.crypt
rynctl --quiet is-failed rynit-swap.crypt
rynctl --quiet is-failed rynit-linear-base.crypt
disks=(vdc vdd vde)
for index in "${!disks[@]}"; do
    disk=${disks[$index]}
    printf '%s\n' "${virtio_ids[$index]}" > "$virtio_driver/bind"
    for attempt in {1..100}; do
        [[ -b "/dev/$disk" ]] && break
        sleep 0.02
    done
    [[ -b "/dev/$disk" ]]
done
udevadm settle --timeout=10
for name in rynit-data rynit-swap rynit-linear-base; do
    uuid=$(awk -v name="$name" '$1 == name { sub(/^UUID=/, "", $2); print $2 }' /etc/crypttab)
    [[ -e "/dev/disk/by-uuid/$uuid" ]]
done
rynctl reset-failed rynit-data.crypt
rynctl reset-failed rynit-swap.crypt
rynctl reset-failed "$mount_unit"
rynctl reset-failed "$swap_unit"
rynctl reset-failed rynit-linear-base.crypt
rynctl reset-failed rynit-linear-layer.service
rynctl reset-failed "$linear_mount_unit"
rynctl start "$mount_unit"
[[ $(<"$data/verification") == 'encrypted test data' ]]
rynctl start "$swap_unit"
[[ $(rynctl show "$swap_unit") == *$'SwapActive=1'* ]]
rynctl start "$linear_mount_unit"
[[ $(<"$linear_data/verification") == 'stacked encrypted device-mapper data' ]]
swap_device=$(readlink -f /dev/mapper/rynit-swap)
grep -Fq "$swap_device" /proc/swaps
rynctl stop "$swap_unit"
rynctl stop "$mount_unit"
rynctl stop "$linear_mount_unit"
rynctl stop rynit-linear-layer.service
rynctl stop rynit-swap.crypt
rynctl stop rynit-data.crypt
rynctl stop rynit-linear-base.crypt
[[ ! -e /dev/mapper/rynit-data && ! -e /dev/mapper/rynit-swap && ! -e /dev/mapper/rynit-linear-base && ! -e /dev/mapper/rynit-linear-top ]]
! grep -Fq "$swap_device" /proc/swaps
echo RYNIT_LUKS_HOTPLUG_RECOVERY_VERIFIED
echo RYNIT_DM_LINEAR_HOTPLUG_RECOVERY_VERIFIED

# Direct unit files take the same graph-generated module dependency as crypttab.
rynctl stop rynit-device-mapper.service
rmmod dm_crypt
rmmod dm_mod
[[ ! -e /sys/module/dm_crypt && ! -e /sys/module/dm_mod ]]
rynctl start rynit-direct.crypt
[[ -b /dev/mapper/rynit-direct ]]
[[ $(rynctl show rynit-direct.crypt) == *$'MappingActive=1'* ]]
rynctl stop rynit-direct.crypt
[[ ! -e /dev/mapper/rynit-direct ]]
echo RYNIT_DIRECT_CRYPT_MODULE_DEPENDENCY_VERIFIED
echo RYNIT_LUKS_TEST_COMPLETE
/usr/lib/rynit/schedule-work drain-console
exec rynctl poweroff
