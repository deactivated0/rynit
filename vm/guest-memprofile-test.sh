#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_MEMPROFILE_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
awk '
    /^[[:xdigit:]]+-[[:xdigit:]]+ / {
        if (mapped) {
            printf "RYNIT_PID1_MAP name=%s rss_kib=%d pss_kib=%d\n", name, rss, pss
            count++
            sum_rss += rss
            sum_pss += pss
        }
        name=$0
        for (i=1; i<=5; i++) sub(/^[^ ]+[ ]+/, "", name)
        if (name == "") name="[anonymous]"
        gsub(/[^[:alnum:]_.,/+-]/, "_", name)
        rss=0
        pss=0
        mapped=1
        next
    }
    $1 == "Rss:" { rss += $2 }
    $1 == "Pss:" { pss += $2 }
    END {
        if (mapped) {
            printf "RYNIT_PID1_MAP name=%s rss_kib=%d pss_kib=%d\n", name, rss, pss
            count++
            sum_rss += rss
            sum_pss += pss
        }
        printf "RYNIT_PID1_MAP_SUMMARY maps=%d rss_kib=%d pss_kib=%d\n", count, sum_rss, sum_pss
        if (count == 0 || sum_rss == 0 || sum_pss == 0) exit 1
    }
' /proc/1/smaps
awk '
    $1 == "Rss:" { rss = $2 }
    $1 == "Pss:" { pss = $2 }
    END {
        if (!rss || !pss) exit 1
        printf "RYNIT_PID1_ROLLUP rss_kib=%d pss_kib=%d\n", rss, pss
    }
' /proc/1/smaps_rollup
printf 'RYNIT_PID1_MAP_COMPLETE\n' > /dev/console
if ! IFS= read -r -t 30 response < /dev/console || [[ $response != continue ]]; then
    echo RYNIT_MEMPROFILE_TEST_FAILED reason=serial-handoff
    exit 1
fi
rynctl poweroff
