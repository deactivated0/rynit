#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_ARTIX_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]

if ! rynctl start artix-foundation.target; then
    for unit in udevd.service udev-subsystems.service udev-coldplug.service dbus.service; do
        rynctl status "$unit" || true
        rynlog -u "$unit" || true
    done
    echo RYNIT_ARTIX_TEST_FAILED foundation
    exit 1
fi
rynctl --quiet is-active artix-foundation.target
query_bus() {
    dbus-send --system --print-reply --reply-timeout=3000 --dest=org.freedesktop.DBus \
        /org/freedesktop/DBus org.freedesktop.DBus.ListNames
}
query_bus | grep -F 'string "org.freedesktop.DBus"'
bus_pid() { rynctl show dbus.service | sed -n 's/^MainPID=//p'; }
before=$(bus_pid)
[[ $before =~ ^[1-9][0-9]*$ && $(readlink "/proc/$before/exe") == /usr/bin/dbus-daemon ]]
echo "RYNIT_ARTIX_BUS_READY pid=$before"

[[ $(blockdev --getsize64 /dev/vdb) == 67108864 ]]
boot_slot=$(basename "$(readlink -f /sys/class/block/vda/device/..)")
slot=$(basename "$(readlink -f /sys/class/block/vdb/device/..)")
[[ $slot != "$boot_slot" && $slot =~ ^[[:xdigit:]]{4}:[[:xdigit:]]{2}:[[:xdigit:]]{2}\.[0-7]$ ]]
alias_path=/dev/disk/by-path/pci-$slot
[[ -L $alias_path && $(readlink -f "$alias_path") == /dev/vdb ]]
udevadm info --query=property --name="$alias_path" | grep -Fx "ID_PATH=pci-$slot"
echo "RYNIT_ARTIX_COLDPLUG_READY path=$alias_path"

printf '1\n' > "/sys/bus/pci/devices/$slot/remove"
udevadm wait --removed --timeout=10 "$alias_path"
[[ ! -L $alias_path && ! -b /dev/vdb ]]
printf '1\n' > /sys/bus/pci/rescan
udevadm wait --timeout=10 "$alias_path"
[[ -L $alias_path && $(readlink -f "$alias_path") == /dev/vdb ]]
udevadm info --query=property --name="$alias_path" | grep -Fx "ID_PATH=pci-$slot"
echo "RYNIT_ARTIX_HOTPLUG_READY path=$alias_path"

rynctl restart dbus.service
query_bus | grep -F 'string "org.freedesktop.DBus"'
after=$(bus_pid)
[[ $after =~ ^[1-9][0-9]*$ && $after != "$before" ]]
echo "RYNIT_ARTIX_BUS_RESTARTED pid=$after"
echo RYNIT_ARTIX_TEST_COMPLETE
rynctl poweroff
