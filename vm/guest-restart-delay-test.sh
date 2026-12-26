#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_RESTART_DELAY_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
rm -f /run/rynit-restart-delay.log
rynctl start restart-delay.service
for ((attempt = 0; attempt < 300; attempt++)); do
    lines=0
    if [[ -f /run/rynit-restart-delay.log ]]; then
        lines=$(wc -l < /run/rynit-restart-delay.log)
    fi
    if ((lines >= 3)); then
        break
    fi
    sleep 0.02
done
rynctl stop restart-delay.service
mapfile -t starts < /run/rynit-restart-delay.log
(( ${#starts[@]} >= 3 ))
first_delay_ns=$((starts[1] - starts[0]))
second_delay_ns=$((starts[2] - starts[1]))
((first_delay_ns >= 200000000 && first_delay_ns < 900000000))
((second_delay_ns >= 400000000 && second_delay_ns < 1400000000))
((second_delay_ns > first_delay_ns + 100000000))
printf 'RYNIT_RESTART_DELAY_VERIFIED first_ns=%s second_ns=%s\n' \
    "$first_delay_ns" "$second_delay_ns" > /dev/console
echo RYNIT_RESTART_DELAY_TEST_COMPLETE > /dev/console
rynctl poweroff
