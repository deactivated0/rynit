#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_DM_LINEAR_LAYER_FAILED line=$LINENO' ERR

[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
mode=${1:?expected start or stop}
name=rynit-linear-top
lower=/dev/mapper/rynit-linear-base

case $mode in
    start)
        [[ -b $lower ]]
        if dmsetup info "$name" >/dev/null 2>&1; then
            echo "device-mapper mapping already exists: $name" >&2
            exit 1
        fi
        sectors=$(blockdev --getsz "$lower")
        [[ $sectors =~ ^[1-9][0-9]*$ ]]
        dmsetup create "$name" --uuid RYNIT-DM-LINEAR-TEST \
            --table "0 $sectors linear $lower 0"
        udevadm settle --timeout=5
        [[ -b /dev/mapper/$name ]]
        identity=$(dmsetup info -c --noheadings -o name,uuid,major,minor "$name" | xargs)
        echo "RYNIT_DM_LINEAR_LAYER_READY sectors=$sectors identity=$identity"
        ;;
    stop)
        if dmsetup info "$name" >/dev/null 2>&1; then
            dmsetup remove "$name"
        fi
        [[ ! -e /dev/mapper/$name ]]
        echo RYNIT_DM_LINEAR_LAYER_REMOVED
        ;;
    *)
        echo "unknown device-mapper operation: $mode" >&2
        exit 2
        ;;
esac
