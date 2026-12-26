#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_ENVIRONMENT_FILE_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(readlink /proc/1/exe) == /usr/bin/rynit ]]
root=/run/rynit-environment-file
mkdir -p "$root"
cat > "$root/first.env" <<'ENV'
BASE=from-first
OVERRIDE=from-first
SPACED="two words"
ENV
cat > "$root/second.env" <<'ENV'
OVERRIDE=from-second
LATE=from-second
ENV
chmod 600 "$root/first.env" "$root/second.env"

cat > /etc/rynit/system/environment-file-success.service <<'UNIT'
[Unit]
Description=Check ordered and optional EnvironmentFile values
[Service]
Type=oneshot
EnvironmentFile=/run/rynit-environment-file/first.env
EnvironmentFile=/run/rynit-environment-file/second.env
EnvironmentFile=-/run/rynit-environment-file/optional.env
Environment=OVERRIDE=from-inline
ExecStart=/usr/lib/rynit/guest-environment-file-probe
UNIT

cat > /etc/rynit/system/environment-file-required-missing.service <<'UNIT'
[Unit]
Description=Reject a missing required environment file
[Service]
EnvironmentFile=/run/rynit-environment-file/missing.env
ExecStart=/usr/bin/touch /run/rynit-environment-file/should-not-run
UNIT

rynctl daemon-reload
rynctl start environment-file-success.service
grep -qx 'BASE=from-first' "$root/observed"
grep -qx 'OVERRIDE=from-inline' "$root/observed"
grep -qx 'SPACED=two words' "$root/observed"
grep -qx 'LATE=from-second' "$root/observed"
grep -qx 'OPTIONAL=unset' "$root/observed"
if rynctl start environment-file-required-missing.service; then
    echo 'service with missing required EnvironmentFile unexpectedly started' >&2
    exit 1
fi
rynctl --quiet is-failed environment-file-required-missing.service
[[ ! -e $root/should-not-run ]]

rynctl stop environment-file-success.service
rynctl reset-failed environment-file-required-missing.service
rm -f /etc/rynit/system/environment-file-{success,required-missing}.service
rynctl daemon-reload
echo RYNIT_ENVIRONMENT_FILE_TEST_COMPLETE
rynctl poweroff
