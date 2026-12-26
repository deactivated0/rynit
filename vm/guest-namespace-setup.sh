#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_NAMESPACE_TEST_FAILED setup-line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
install -m755 "$(dirname "$0")/guest-namespace-test.sh" /usr/lib/rynit/guest-namespace-test
units=/etc/rynit/system
cat > "$units/namespace-lab.target" <<'UNIT'
[Unit]
Requires=namespace-driver.service
UNIT
cat > "$units/namespace-driver.service" <<'UNIT'
[Unit]
Requires=default.target
[Service]
ExecStart=/usr/lib/rynit/guest-namespace-test
Console=yes
UNIT
cat > "$units/namespace-propagation.service" <<'UNIT'
[Service]
Type=notify
PrivateMounts=yes
ExecStart=/usr/lib/rynit/guest-namespace-test propagation
Console=yes
UNIT

for mode in control sandbox sandbox-again root-ro; do
    unit=$units/namespace-$mode.service
    cat > "$unit" <<UNIT
[Service]
Type=oneshot
ExecStart=/usr/lib/rynit/lab-fixture namespace $mode
Console=yes
UNIT
    if [[ $mode != root-ro ]]; then
        printf '%s\n' 'User=65200' 'Group=65200' >> "$unit"
    fi
    case $mode in
        sandbox*)
            printf '%s\n' 'PrivateTmp=yes' 'SeccompProfile=hardened' 'WorkingDirectory=/tmp' \
                'ReadOnlyPaths=/run/rynit-namespace-lab/read-only' >> "$unit"
            ;;
        root-ro)
            printf '%s\n' 'CapabilityBoundingSet=' 'WorkingDirectory=/run/rynit-namespace-lab/read-only' \
                'ReadOnlyPaths=/run/rynit-namespace-lab/read-only' >> "$unit"
            ;;
    esac
done

cat > "$units/namespace-symlink.service" <<'UNIT'
[Service]
Type=oneshot
User=65200
Group=65200
ExecStart=/usr/bin/touch /tmp/rynit-namespace-must-not-exec
ReadOnlyPaths=/run/rynit-namespace-lab/read-only /run/rynit-namespace-lab/symlink-view
UNIT
cat > "$units/namespace-writable-parent.service" <<'UNIT'
[Service]
Type=oneshot
User=65200
Group=65200
ExecStart=/usr/bin/touch /tmp/rynit-namespace-must-not-exec
ReadOnlyPaths=/run/rynit-namespace-lab/read-only/nested
UNIT
cat > "$units/namespace-denied-cwd.service" <<'UNIT'
[Service]
Type=oneshot
User=65200
Group=65200
ExecStart=/usr/bin/touch /tmp/rynit-namespace-must-not-exec
PrivateMounts=yes
WorkingDirectory=/run/rynit-namespace-lab/sealed
UNIT
for mode in plain isolated; do
    unit=$units/namespace-timing-$mode.service
    cat > "$unit" <<'UNIT'
[Service]
Type=oneshot
User=65200
Group=65200
ExecStart=/usr/bin/true
UNIT
    if [[ $mode == isolated ]]; then
        printf '%s\n' 'PrivateTmp=yes' 'ReadOnlyPaths=/usr /etc' >> "$unit"
    fi
done
rynalyze compile
sync
echo RYNIT_NAMESPACE_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
