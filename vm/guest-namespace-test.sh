#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_NAMESPACE_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
base=/run/rynit-namespace-lab
if [[ ${1:-} == propagation ]]; then
    [[ $(readlink /proc/self/ns/mnt) != "$(<"$base/manager-ns")" ]]
    mount -t tmpfs -o nodev,nosuid,noexec,size=1m tmpfs "$base/service-target"
    printf service > "$base/service-target/visible"
    bash -c '[[ $(<"$1/service-target/visible") == service ]]' _ "$base"
    /usr/lib/rynit/lab-fixture ready-only
    read -r -t 8 request < "$base/request"
    [[ $request == check && ! -e $base/manager-target/visible ]]
    [[ -z $(awk -v path="$base/manager-target" '$5 == path { print }' /proc/self/mountinfo) ]]
    printf 'private\n' > "$base/reply"
    exec sleep infinity
fi

mkdir -m 755 "$base"
mkdir -p "$base/read-only/nested" "$base/"{service-target,manager-target}
mkdir -m 700 "$base/sealed"
readlink /proc/1/ns/mnt > "$base/manager-ns"
chmod 777 "$base/read-only"
mount -t tmpfs -o mode=0777,nodev,nosuid,noexec,size=1m tmpfs "$base/read-only/nested"
ln -s read-only "$base/symlink-view"
trap 'umount "$base/manager-target" 2>/dev/null || true; umount "$base/read-only/nested" 2>/dev/null || true' EXIT
touch /tmp/rynit-shared-namespace /var/tmp/rynit-shared-namespace
for mode in control sandbox sandbox-again root-ro; do
    rynctl start "namespace-$mode.service"
done
for mode in symlink writable-parent denied-cwd; do
    unit=namespace-$mode.service
    if message=$(rynctl start "$unit" 2>&1); then
        echo "RYNIT_NAMESPACE_TEST_FAILED unexpected-launch=$mode"
        exit 1
    fi
    case $mode in
        symlink) [[ $message == *'Not a directory'* || $message == *'Too many levels of symbolic links'* ]] ;;
        writable-parent) [[ $message == *'Operation not permitted'* ]] ;;
        denied-cwd) [[ $message == *'Permission denied'* ]] ;;
    esac
    printf 'RYNIT_NAMESPACE_REJECTED %s %s\n' "$mode" "$message"
    rynctl --quiet is-failed "$unit"
    [[ ! -e /tmp/rynit-namespace-must-not-exec && ! -d /sys/fs/cgroup/rynit/$unit ]]
done
[[ ! -e $base/read-only/new && ! -e $base/read-only/nested/new && ! -e $base/read-only/relative ]]
for directory in /tmp /var/tmp; do
    [[ -f $directory/rynit-shared-namespace ]]
    [[ ! -e $directory/rynit-first-namespace && ! -e $directory/rynit-second-namespace ]]
done
rynctl restart namespace-control.service

mkfifo "$base/request" "$base/reply"
exec 3<> "$base/request" 4<> "$base/reply"
rynctl start namespace-propagation.service
[[ ! -e $base/service-target/visible ]]
[[ -z $(awk -v path="$base/service-target" '$5 == path { print }' /proc/self/mountinfo) ]]
mount -t tmpfs -o nodev,nosuid,noexec,size=1m tmpfs "$base/manager-target"
printf manager > "$base/manager-target/visible"
printf 'check\n' >&3
read -r -t 8 response <&4
[[ $response == private ]]
rynctl stop namespace-propagation.service
umount "$base/manager-target"
umount "$base/read-only/nested"
trap - EXIT
echo RYNIT_NAMESPACE_PROPAGATION_BOTH_DIRECTIONS
/usr/lib/rynit/lab-fixture namespace-latency
/usr/lib/rynit/schedule-work drain-console
echo RYNIT_NAMESPACE_TEST_COMPLETE
/usr/lib/rynit/schedule-work drain-console
exec rynctl poweroff
