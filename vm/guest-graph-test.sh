#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_GRAPH_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
findmnt --noheadings --mountpoint /var/lib/rynit/graph-lab --types tmpfs
[[ -f /run/graph-enabled ]]
rynctl --quiet is-active graph-enabled.service
cache=/etc/rynit/graph.cache
unit=/etc/rynit/system/graph-optional.service
case " $(</proc/cmdline) " in
    *" rynit.graph_lab=fresh "*)
        : > /run/graph-before-events
        rynctl start graph-before-early.service
        [[ $(cat /run/graph-before-events) == early ]]
        if rynctl --quiet is-active graph-before-late.service; then
            echo RYNIT_GRAPH_TEST_FAILED before-pulled-later-unit
            exit 1
        fi
        rynctl stop graph-before-early.service
        : > /run/graph-before-events
        rynctl start graph-before.target
        [[ $(cat /run/graph-before-events) == $'early\nlate' ]]
        echo RYNIT_GRAPH_BEFORE_ORDER_SUCCESS no_pull=1 ordering=1
        # The fresh compiled graph contains lab-resource-limit. Check that
        # its decoded limits reach the service process before altering inputs.
        rynctl start lab-resource-limit.service
        limit_pid=$(rynctl show lab-resource-limit.service | sed -n 's/^MainPID=//p')
        [[ $limit_pid =~ ^[1-9][0-9]*$ ]]
        awk '$1 == "Max" && $2 == "open" && $3 == "files" && $4 == 32 && $5 == 48 {found=1} END {exit !found}' "/proc/$limit_pid/limits"
        awk '$1 == "Max" && $2 == "core" && $3 == "file" && $4 == "size" && $5 == 0 && $6 == 0 {found=1} END {exit !found}' "/proc/$limit_pid/limits"
        awk '$1 == "Max" && $2 == "address" && $3 == "space" && $4 == 268435456 && $5 == 268435456 {found=1} END {exit !found}' "/proc/$limit_pid/limits"
        awk '$1 == "Max" && $2 == "processes" && $3 == 64 && $4 == 128 {found=1} END {exit !found}' "/proc/$limit_pid/limits"
        rynctl stop lab-resource-limit.service
        echo RYNIT_GRAPH_RESOURCE_LIMITS_VERIFIED
        rynctl start graph-optional.service
        [[ -f /run/graph-original ]]
        rynctl stop graph-optional.service
        rm /run/graph-original
        sed -i 's@/run/graph-original@/run/graph-changed@' "$unit"
        rynctl daemon-reload
        rynctl start graph-optional.service
        [[ -f /run/graph-changed && ! -e /run/graph-original ]]
        hash=$(sha256sum "$cache")
        printf '%s\n' 'InvalidDirective=yes' >> "$unit"
        if rynalyze compile --fstab /etc/fstab || rynctl daemon-reload; then
            echo RYNIT_GRAPH_TEST_FAILED invalid-configuration-accepted
            exit 1
        fi
        [[ $(sha256sum "$cache") == "$hash" ]]
        rm /run/graph-changed
        rynctl restart graph-optional.service
        [[ -f /run/graph-changed && ! -e /run/graph-original ]]
        sed -i '$d' "$unit"
        rynalyze compile --fstab /etc/fstab
        sed -i 's@/run/graph-changed@/run/graph-stale@' "$unit"
        echo RYNIT_GRAPH_FRESH_COMPLETE
        ;;
    *" rynit.graph_lab=stale "*)
        rynctl start graph-optional.service
        [[ -f /run/graph-stale && ! -e /run/graph-changed ]]
        rynalyze compile --fstab /etc/fstab
        printf bad | dd of="$cache" bs=1 seek=8 conv=notrunc status=none
        echo RYNIT_GRAPH_STALE_COMPLETE
        ;;
    *" rynit.graph_lab=corrupt "*)
        rynctl start graph-optional.service
        [[ -f /run/graph-stale && ! -e /run/graph-changed ]]
        echo RYNIT_GRAPH_CORRUPT_COMPLETE
        ;;
    *)
        echo RYNIT_GRAPH_TEST_FAILED missing-phase
        exit 1
        ;;
esac
exec rynctl poweroff
