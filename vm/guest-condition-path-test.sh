#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_CONDITION_PATH_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(readlink /proc/1/exe) == /usr/bin/rynit ]]
root=/run/rynit-condition-path
mkdir -p "$root"

cat > /etc/rynit/system/condition-positive.service <<UNIT
[Unit]
Description=Require two paths before execution
ConditionPathExists=$root/first
ConditionPathExists=$root/second
[Service]
Type=oneshot
ExecStart=/usr/bin/touch $root/positive-ran
UNIT

cat > /etc/rynit/system/condition-dependent.service <<UNIT
[Unit]
Description=Required dependent of a conditionally skipped service
Requires=condition-positive.service
[Service]
Type=oneshot
ExecStart=/usr/bin/touch $root/dependent-ran
UNIT

cat > /etc/rynit/system/condition-negative.service <<UNIT
[Unit]
Description=Require a path to be absent
ConditionPathExists=!$root/negative
[Service]
Type=oneshot
ExecStart=/usr/bin/sh -c 'echo run >> $root/negative-runs'
UNIT

rynctl daemon-reload

# An unmet positive condition is skipped, not failed, and does not prevent a
# hard-required dependent from completing.
rynctl start condition-dependent.service
[[ ! -e $root/positive-ran && -e $root/dependent-ran ]]
if rynctl --quiet is-failed condition-positive.service; then
    echo 'unmet path condition incorrectly marked the unit failed' >&2
    exit 1
fi
if rynctl start condition-positive.service; then
    :
else
    echo 'retrying a skipped service should remain a successful job' >&2
    exit 1
fi
[[ ! -e $root/positive-ran ]]
touch "$root/first"
rynctl start condition-positive.service
[[ ! -e $root/positive-ran ]]
touch "$root/second"
rynctl start condition-positive.service
[[ -e $root/positive-ran ]]

# Negation is re-evaluated on a new start after the previous oneshot exits.
rynctl start condition-negative.service
[[ $(wc -l < "$root/negative-runs") == 1 ]]
touch "$root/negative"
rynctl start condition-negative.service
[[ $(wc -l < "$root/negative-runs") == 1 ]]

rynctl stop condition-dependent.service
rynctl stop condition-positive.service
rynctl stop condition-negative.service
rm -f /etc/rynit/system/condition-{positive,dependent,negative}.service
rynctl daemon-reload
echo RYNIT_CONDITION_PATH_TEST_COMPLETE
rynctl poweroff
