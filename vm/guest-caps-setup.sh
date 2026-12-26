#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_CAPS_TEST_FAILED setup-line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
install -m755 "$(dirname "$0")/guest-caps-test.sh" /usr/lib/rynit/guest-caps-test
install -m755 /usr/bin/chown /usr/lib/rynit/guest-file-cap-chown
cat > /usr/lib/rynit/guest-caps-limited-init <<'INIT'
#!/usr/bin/bash
set -Eeuo pipefail
trap 'echo RYNIT_CAPS_TEST_FAILED limited-init-line=$LINENO' ERR
[[ $$ == 1 && $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
exec /usr/bin/setpriv --bounding-set=-chown /usr/bin/rynit
INIT
chmod 755 /usr/lib/rynit/guest-caps-limited-init
setcap cap_chown=ep /usr/lib/rynit/guest-file-cap-chown
cat > /etc/rynit/system/caps-lab.target <<'UNIT'
[Unit]
Description=Verify service capability controls in Artix KVM
Requires=caps-driver.service
UNIT
cat > /etc/rynit/system/caps-driver.service <<'UNIT'
[Unit]
Description=Exercise bounding, ambient inheritance and file capability controls
Requires=default.target
[Service]
ExecStart=/usr/lib/rynit/guest-caps-test
Console=yes
UNIT
for mode in root-none root-chown user-none user-chown file-blocked root-default; do
    unit=/etc/rynit/system/caps-$mode.service
    cat > "$unit" <<UNIT
[Service]
Type=oneshot
ExecStart=/usr/lib/rynit/guest-caps-test $mode
Console=yes
UNIT
    case $mode in
        root-none) echo 'CapabilityBoundingSet=' >> "$unit" ;;
        root-chown) echo 'CapabilityBoundingSet=CAP_CHOWN' >> "$unit" ;;
        user-none|user-chown)
            printf '%s\n' 'User=65200' 'Group=65200' 'CapabilityBoundingSet=CAP_CHOWN' >> "$unit"
            if [[ $mode == user-chown ]]; then
                echo 'AmbientCapabilities=CAP_CHOWN' >> "$unit"
            fi
            ;;
        file-blocked)
            printf '%s\n' 'User=65200' 'Group=65200' 'CapabilityBoundingSet=' 'NoNewPrivileges=no' >> "$unit" ;;
    esac
done
rynalyze verify
sync
echo RYNIT_CAPS_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
