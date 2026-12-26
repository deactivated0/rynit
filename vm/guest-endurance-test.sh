#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_ENDURANCE_TEST_FAILED line=$LINENO' ERR

fd_count() {
    local -a fds
    shopt -s nullglob
    fds=(/proc/1/fd/*)
    shopt -u nullglob
    printf '%s' "${#fds[@]}"
}

rss_kib() {
    awk '$1 == "VmRSS:" {print $2}' /proc/1/status
}

pss_kib() {
    awk '$1 == "Pss:" {print $2}' /proc/1/smaps_rollup
}

for _ in {1..50}; do
    rynctl --quiet is-active default.target
done
for _ in {1..10}; do
    rynctl start endurance-once.service
done
[[ ! -d /sys/fs/cgroup/rynit/endurance-once.service ]]
sleep 2

baseline_fds=$(fd_count)
baseline_rss=$(rss_kib)
baseline_pss=$(pss_kib)
max_rss=$baseline_rss
max_pss=$baseline_pss

printf '\n'
for sample in {1..60}; do
    for _ in {1..100}; do
        rynctl --quiet is-active default.target
    done
    for _ in {1..10}; do
        rynctl start endurance-once.service
        [[ ! -d /sys/fs/cgroup/rynit/endurance-once.service ]]
    done

    fds=$(fd_count)
    rss=$(rss_kib)
    pss=$(pss_kib)
    threads=$(awk '$1 == "Threads:" {print $2}' /proc/1/status)
    [[ $fds == "$baseline_fds" ]]
    [[ $threads == 1 ]]
    (( rss > 0 && pss > 0 ))
    (( rss > max_rss )) && max_rss=$rss || true
    (( pss > max_pss )) && max_pss=$pss || true
    printf 'RYNIT_ENDURANCE_SAMPLE sample=%02d fds=%s rss_kib=%s pss_kib=%s threads=%s\n' \
        "$sample" "$fds" "$rss" "$pss" "$threads"
    sleep 9
done

final_rss=$(rss_kib)
final_pss=$(pss_kib)
(( max_rss <= baseline_rss + 8192 ))
(( max_pss <= baseline_pss + 8192 ))
printf 'RYNIT_ENDURANCE_SUMMARY samples=60 baseline_fds=%s final_fds=%s baseline_rss_kib=%s max_rss_kib=%s final_rss_kib=%s baseline_pss_kib=%s max_pss_kib=%s final_pss_kib=%s lifecycle_runs=610\n' \
    "$baseline_fds" "$(fd_count)" "$baseline_rss" "$max_rss" "$final_rss" \
    "$baseline_pss" "$max_pss" "$final_pss"
printf 'RYNIT_ENDURANCE_TEST_COMPLETE\n' > /dev/ttyS0
rynctl poweroff
