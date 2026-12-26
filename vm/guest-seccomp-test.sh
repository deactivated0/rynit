#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SECCOMP_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
mkdir /run/rynit-seccomp-mount
for mode in control filtered mount-control mount-filtered; do
    rynctl start "seccomp-$mode.service"
done

# Launch the unprivileged control again after the filtered service.
rynctl restart seccomp-control.service
rmdir /run/rynit-seccomp-mount

runtime=/run/rynit-seccomp-user
install -d -m700 -o 65200 -g 65200 "$runtime" "$runtime/config"
cat > "$runtime/config/default.target" <<'UNIT'
[Unit]
Requires=probe.service
UNIT
cat > "$runtime/config/probe.service" <<'UNIT'
[Service]
Type=oneshot
ExecStart=/usr/bin/bash -c 'exec /usr/lib/rynit/lab-fixture seccomp filtered > /run/rynit-seccomp-user/verified'
LimitCORE=0
SeccompProfile=hardened
UNIT
chown 65200:65200 "$runtime/config/"*
as_user() {
    /usr/bin/setpriv --reuid=65200 --regid=65200 --clear-groups -- \
        env "XDG_RUNTIME_DIR=$runtime" "$@"
}
as_user rynit --user --config "$runtime/config" &
manager=$!
ready=0
for attempt in {1..100}; do
    if as_user rynctl --user --quiet is-active default.target >/dev/null 2>&1; then
        ready=1
        break
    fi
    kill -0 "$manager"
    sleep 0.02
done
[[ $ready == 1 ]]
grep -qx 'RYNIT_SECCOMP_PROBE descendant uid=65200' "$runtime/verified"
grep -qx 'RYNIT_SECCOMP_PROBE filtered uid=65200' "$runtime/verified"
as_user rynctl --user exit
wait "$manager"
echo RYNIT_SECCOMP_USER_MANAGER_COMPLETE
echo RYNIT_SECCOMP_TEST_COMPLETE
exec rynctl poweroff
