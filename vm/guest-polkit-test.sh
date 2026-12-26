#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_POLKIT_TEST_FAILED line=$LINENO' ERR
[[ $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]

owner_pid() {
    dbus-send --system --print-reply --reply-timeout=3000 --dest=org.freedesktop.DBus \
        /org/freedesktop/DBus org.freedesktop.DBus.GetConnectionUnixProcessID \
        string:org.freedesktop.PolicyKit1 | awk '$1 == "uint32" { print $2 }'
}
assert_policy() {
    local result
    for user in rynit-policy-test rynit-policy-denied; do
        result=0
        timeout 5 runuser -u "$user" -- bash -c '
            start=$(awk "{print \$22}" "/proc/$$/stat")
            exec pkcheck --action-id org.rynit.lab.probe --process "$$,$start,$UID"
        ' || result=$?
        case "$user" in
            rynit-policy-test) [[ $result == 0 ]] ;;
            rynit-policy-denied) [[ $result == 1 ]] ;;
        esac
        printf 'RYNIT_POLKIT_POLICY user=%s exit=%d\n' "$user" "$result"
    done
}

rynctl --quiet is-active polkit
old=$(owner_pid)
[[ $old =~ ^[1-9][0-9]*$ && $(readlink "/proc/$old/exe") == /usr/lib/polkit-1/polkitd ]]
assert_policy
kill -TERM "$old"
timeout 8 bash -c 'until [[ ! -e /proc/$1 ]]; do sleep .05; done' _ "$old"
rynctl restart polkit
new=$(owner_pid)
[[ $new =~ ^[1-9][0-9]*$ && $new != "$old" && $(readlink "/proc/$new/exe") == /usr/lib/polkit-1/polkitd ]]
assert_policy
echo RYNIT_POLKIT_TEST_COMPLETE
rynctl poweroff
