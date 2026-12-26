#!/usr/bin/env bash
set -Eeuo pipefail
mode=${1:-driver}
trap 'echo RYNIT_CAPS_TEST_FAILED mode=$mode line=$LINENO' ERR
[[ $(</sys/class/dmi/id/product_name) == RynitLab ]]
scratch=/run/rynit-capability-test
if [[ $mode == driver ]]; then
    [[ $EUID == 0 && $(readlink /proc/1/exe) == /usr/bin/rynit ]]
    install -d -m1777 "$scratch"
    if grep -qw 'rynit.caps_missing=1' /proc/cmdline; then
        if rynctl start caps-user-chown.service; then exit 1; fi
        rynctl --quiet is-failed caps-user-chown.service
        [[ ! -e $scratch/user-chown && ! -d /sys/fs/cgroup/rynit/caps-user-chown.service ]]
        echo RYNIT_CAPS_LIMITED_COMPLETE
        exec rynctl poweroff
    fi
    for case_name in root-none root-chown user-none user-chown file-blocked root-default; do
        rynctl start "caps-$case_name.service"
    done
    [[ $(stat -c %u "$scratch/root-none") == 0 ]]
    [[ $(stat -c %u "$scratch/root-chown") == 65201 ]]
    [[ $(stat -c %u "$scratch/user-none") == 65200 ]]
    [[ $(stat -c %u "$scratch/user-chown") == 65201 ]]
    [[ $(stat -c %u "$scratch/file-blocked") == 65200 ]]
    [[ $(stat -c %u "$scratch/root-default") == 65201 ]]
    echo RYNIT_CAPS_TEST_COMPLETE
    exec rynctl poweroff
fi

declare -A status
while read -r key value rest; do
    case $key in
        CapInh:|CapPrm:|CapEff:|CapBnd:|CapAmb:|NoNewPrivs:|Gid:)
            status[${key%:}]=$value ;;
    esac
done < /proc/self/status
for mask in CapInh CapPrm CapEff CapBnd CapAmb; do
    [[ ${status[$mask]} =~ ^[0-9a-f]{16}$ ]]
done
zero=0000000000000000
chown=0000000000000001
file=$scratch/$mode
: > "$file"
case $mode in
    root-none)
        [[ $EUID == 0 && ${status[CapInh]} == "$zero" && ${status[CapPrm]} == "$zero" &&
            ${status[CapEff]} == "$zero" && ${status[CapBnd]} == "$zero" && ${status[CapAmb]} == "$zero" &&
            ${status[NoNewPrivs]} == 1 ]]
        if /usr/bin/chown 65201 "$file"; then exit 1; fi
        ;;
    root-chown)
        [[ $EUID == 0 && ${status[CapInh]} == "$zero" && ${status[CapPrm]} == "$chown" &&
            ${status[CapEff]} == "$chown" && ${status[CapBnd]} == "$chown" && ${status[CapAmb]} == "$zero" &&
            ${status[NoNewPrivs]} == 1 ]]
        /usr/bin/chown 65201 "$file"
        ;;
    user-none)
        [[ $EUID == 65200 && ${status[Gid]} == 65200 && ${status[CapInh]} == "$zero" &&
            ${status[CapPrm]} == "$zero" && ${status[CapEff]} == "$zero" &&
            ${status[CapBnd]} == "$chown" && ${status[CapAmb]} == "$zero" &&
            ${status[NoNewPrivs]} == 1 ]]
        if /usr/bin/chown 65201 "$file"; then exit 1; fi
        ;;
    user-chown)
        [[ $EUID == 65200 && ${status[Gid]} == 65200 && ${status[CapInh]} == "$chown" &&
            ${status[CapPrm]} == "$chown" && ${status[CapEff]} == "$chown" &&
            ${status[CapBnd]} == "$chown" && ${status[CapAmb]} == "$chown" &&
            ${status[NoNewPrivs]} == 1 ]]
        /usr/bin/chown 65201 "$file"
        ;;
    file-blocked)
        [[ $EUID == 65200 && ${status[CapBnd]} == "$zero" && ${status[CapEff]} == "$zero" &&
            ${status[NoNewPrivs]} == 0 ]]
        result=0
        /usr/lib/rynit/guest-file-cap-chown 65201 "$file" || result=$?
        [[ $result == 126 ]]
        ;;
    root-default)
        # This unconfigured root unit runs after the constrained launches.
        [[ $EUID == 0 && ${status[CapBnd]} != "$chown" && ${status[CapEff]} != "$chown" ]]
        /usr/bin/chown 65201 "$file"
        ;;
    *) exit 1 ;;
esac
printf 'RYNIT_CAPS_CASE %s uid=%s inheritable=%s permitted=%s effective=%s bounding=%s ambient=%s nnp=%s\n' \
    "$mode" "$EUID" "${status[CapInh]}" "${status[CapPrm]}" "${status[CapEff]}" \
    "${status[CapBnd]}" "${status[CapAmb]}" "${status[NoNewPrivs]}"
