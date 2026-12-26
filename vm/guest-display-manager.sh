#!/usr/bin/env bash
set -Eeuo pipefail

diagnostics() {
    status=$?
    failed_command=$BASH_COMMAND
    failed_line=${BASH_LINENO[0]:-unknown}
    trap - ERR
    echo "RYNIT_DISPLAY_MANAGER_FAILED line=$failed_line status=$status command=$failed_command"
    rynctl status sddm.service || true
    rynctl status graphical.target || true
    rynctl status artix-foundation.target || true
    rynctl status tmpfiles-setup.service || true
    rynctl status devices.target || true
    rynctl status dbus.service || true
    rynctl status elogind.service || true
    rynlog -u sddm.service --json || true
    rynlog -u reexec-desktop-trigger.service || true
    rynlog -u tmpfiles-setup.service --json || true
    rynlog -u artix-foundation.target --json || true
    ps -eo pid,ppid,user,stat,wchan:24,args | head -n 100 || true
    ps -eo pid,ppid,user,stat,wchan:24,args | grep -E '[s]ddm|[X]org|[e]tmpfiles|[r]ynit|[e]logind|[d]bus' || true
    loginctl list-seats --no-legend 2>&1 || true
    loginctl seat-status seat0 2>&1 || true
    loginctl show-seat seat0 -p CanGraphical -p CanMultiSession -p ActiveSession 2>&1 || true
    loginctl list-sessions --no-legend 2>&1 || true
    echo "RYNIT_DISPLAY_KERNEL release=$(uname -r)"
    ls -la /dev/dri /sys/class/drm /sys/class/graphics 2>&1 || true
    grep -E 'bochs|drm' /proc/modules || true
    for device in /sys/bus/pci/devices/*; do
        [[ -e $device ]] || continue
        printf 'RYNIT_DISPLAY_PCI path=%s modalias=%s driver=%s\n' \
            "$device" "$(cat "$device/modalias" 2>/dev/null || true)" \
            "$(basename "$(readlink "$device/driver" 2>/dev/null || echo none)")"
    done
    dmesg | tail -n 60 || true
    for path in /dev/tty0 /dev/tty1 /dev/tty2 /dev/dri /dev/input /run/sddm /var/lib/sddm; do
        ls -la "$path" 2>&1 || true
    done
    if [[ -f /usr/lib/tmpfiles.d/sddm.conf ]]; then
        echo '--- /usr/lib/tmpfiles.d/sddm.conf ---'
        cat /usr/lib/tmpfiles.d/sddm.conf || true
        etmpfiles --cat-config /usr/lib/tmpfiles.d/sddm.conf || true
    fi
    for path in /etc/sddm.conf /etc/sddm.conf.d/80-rynit-display-test.conf \
                /usr/lib/sddm/sddm.conf.d/default.conf /usr/share/sddm/scripts/Xsetup; do
        if [[ -f $path ]]; then
            echo "--- $path ---"
            sed -n '1,160p' "$path" || true
        fi
    done
    if [[ -n ${runtime-} ]]; then
        find "$runtime" -maxdepth 2 -printf '%M %u:%g %p\n' 2>/dev/null | head -n 100 || true
    fi
    ls -la /run/user 2>/dev/null || true
    cat /tmp/rynit-desktop-session.log 2>/dev/null || true
    loginctl list-sessions --no-legend 2>/dev/null || true
    if [[ -n ${home-} ]]; then
        find "$home/.config/rynit/user" -maxdepth 1 -type f -print -exec sed -n '1,100p' {} \; 2>/dev/null || true
    fi
    ps -eo pid,ppid,user,stat,args | grep -E '[r]ynit|[l]abwc|[w]ireplumber|[p]ipewire|[p]olkit' || true
    tail -n 60 /var/log/Xorg.0.log 2>/dev/null || true
    tail -n 60 /var/log/sddm.log 2>/dev/null || true
    rynctl poweroff || true
    exit "$status"
}
trap diagnostics ERR

[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
greeter_only=0
desktop_reexec=0
probe_sddm_prestart=0
for argument in $(</proc/cmdline); do
    case $argument in
        rynit.display-manager-mode=greeter) greeter_only=1 ;;
        rynit.display-manager-mode=reexec) desktop_reexec=1 ;;
        rynit.display-manager-probe-sddm-prestart=1) probe_sddm_prestart=1 ;;
        rynit.display-manager-mode=*)
            echo "RYNIT_DISPLAY_MANAGER_FAILED unsupported-mode=${argument#*=}"
            exit 2
            ;;
    esac
done
if (( greeter_only && desktop_reexec )); then
    echo RYNIT_DISPLAY_MANAGER_FAILED conflicting-modes
    exit 2
fi
pacman -Q rynit-artix elogind sddm xorg-server xf86-video-vesa labwc wayland-utils
session_file=/usr/share/wayland-sessions/rynit-labwc.desktop
if ! grep -Fqx 'Exec=/usr/lib/rynit/rynit-desktop-session' "$session_file"; then
    echo "RYNIT_DISPLAY_MANAGER_SESSION_ENTRY_MISSING path=$session_file"
    ls -la /usr/share/wayland-sessions || true
    cat "$session_file" 2>/dev/null || true
    exit 1
fi
[[ -f /usr/lib/rynit/system/sddm.service && -f /usr/lib/rynit/system/graphical.target ]]

process_identity() {
    local pid=$1 stat remainder
    local -a fields
    [[ $pid =~ ^[1-9][0-9]*$ && -r /proc/$pid/stat ]]
    stat=$(</proc/$pid/stat)
    remainder=${stat##*) }
    read -r -a fields <<< "$remainder"
    [[ ${#fields[@]} -gt 19 ]]
    printf '%s:%s\n' "$pid" "${fields[19]}"
}

if ! id ryninteractive >/dev/null 2>&1; then
    useradd --create-home --shell /usr/bin/bash ryninteractive
fi
password=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
[[ $password =~ ^[0-9a-f]{32}$ ]]
printf 'ryninteractive:%s\n' "$password" | chpasswd
unset password

uid=$(id -u ryninteractive)
home=$(getent passwd ryninteractive | cut -d: -f6)
install -d -o ryninteractive -g ryninteractive -m700 "$home/.config/labwc"
install -d -o ryninteractive -g ryninteractive -m700 "$home/.config/rynit"
install -d -o ryninteractive -g ryninteractive -m700 "$home/.config/rynit/user"
cat > "$home/.config/rynit/user/labwc.service" <<'UNIT'
[Unit]
Description=Headless Labwc session under the virtual display-manager test

[Service]
Type=notify
ExecStart=/usr/bin/env WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_HEADLESS_OUTPUTS=1 LABWC_UPDATE_ACTIVATION_ENV=0 /usr/bin/labwc --startup '/usr/lib/rynit/rynit-service-ready wayland'
TimeoutStartSec=12s
TimeoutStopSec=8s
UNIT
chown ryninteractive:ryninteractive "$home/.config/rynit/user/labwc.service"
chmod 600 "$home/.config/rynit/user/labwc.service"
cat > "$home/.config/labwc/autostart" <<'SESSION'
#!/usr/bin/env bash
set -Eeuo pipefail
[[ $(id -un) == ryninteractive && -n ${XDG_SESSION_ID-} ]]
[[ $XDG_RUNTIME_DIR == "/run/user/$EUID" && -n ${WAYLAND_DISPLAY-} ]]
for attempt in {1..300}; do
    if rynctl --user --quiet is-active labwc-desktop.target 2>/dev/null; then
        break
    fi
    (( attempt < 300 ))
    sleep 0.1
done
rynctl --user --quiet is-active labwc-session.target
rynctl --user --quiet is-active pipewire.service
rynctl --user --quiet is-active wireplumber.service
wayland-info > "$XDG_RUNTIME_DIR/rynit-sddm-wayland-info"
grep -q "interface: 'wl_compositor'" "$XDG_RUNTIME_DIR/rynit-sddm-wayland-info"
printf 'uid=%s session=%s wayland=%s\n' "$EUID" "$XDG_SESSION_ID" "$WAYLAND_DISPLAY" > "$XDG_RUNTIME_DIR/rynit-display-manager-session.ready"
if grep -qw 'rynit.desktop-reexec=1' /proc/cmdline; then
    [[ -S /run/rynit/sockets/reexec-desktop-trigger ]]
    for attempt in {1..600}; do
        [[ -s /run/rynit/display-manager-reexec.arm ]] && break
        sleep 0.1
    done
    [[ -s /run/rynit/display-manager-reexec.arm ]]
    read -r sddm_field xorg_field < /run/rynit/display-manager-reexec.arm
    [[ $sddm_field == sddm=* && $xorg_field == xorg=* ]]
    sddm_before=${sddm_field#sddm=}
    xorg_before=${xorg_field#xorg=}
    process_identity() {
        local pid=$1 stat remainder
        local -a fields
        [[ $pid =~ ^[1-9][0-9]*$ && -r /proc/$pid/stat ]]
        stat=$(</proc/$pid/stat)
        remainder=${stat##*) }
        read -r -a fields <<< "$remainder"
        [[ ${#fields[@]} -gt 19 ]]
        printf '%s:%s\n' "$pid" "${fields[19]}"
    }
    [[ $(process_identity "${sddm_before%%:*}") == "$sddm_before" ]]
    [[ $(process_identity "${xorg_before%%:*}") == "$xorg_before" ]]
    manager_before=$(pgrep -u "$EUID" -x rynit | head -n1)
    [[ $(readlink "/proc/$manager_before/exe") == /usr/bin/rynit ]]
    manager_identity_before=$(process_identity "$manager_before")
    bus_before=$(dbus-send --session --print-reply --reply-timeout=3000 --dest=org.freedesktop.DBus \
        /org/freedesktop/DBus org.freedesktop.DBus.GetConnectionUnixProcessID \
        string:org.freedesktop.DBus | awk '$1 == "uint32" {print $2}')
    [[ $bus_before =~ ^[1-9][0-9]*$ ]]
    bus_identity_before=$(process_identity "$bus_before")
    labwc_before=$(rynctl --user show labwc.service | sed -n 's/^MainPID=//p')
    pipewire_before=$(rynctl --user show pipewire.service | sed -n 's/^MainPID=//p')
    wireplumber_before=$(rynctl --user show wireplumber.service | sed -n 's/^MainPID=//p')
    labwc_identity_before=$(process_identity "$labwc_before")
    pipewire_identity_before=$(process_identity "$pipewire_before")
    wireplumber_identity_before=$(process_identity "$wireplumber_before")
    reply=$(/usr/lib/rynit/lab-fixture socket-client unix-datagram \
        /run/rynit/sockets/reexec-desktop-trigger)
    [[ $reply == pid1-reexec-ok ]]
    [[ $(process_identity "${sddm_before%%:*}") == "$sddm_before" ]]
    [[ $(process_identity "${xorg_before%%:*}") == "$xorg_before" ]]
    [[ $(pgrep -u "$EUID" -x rynit | head -n1) == "$manager_before" ]]
    [[ $(process_identity "$manager_before") == "$manager_identity_before" ]]
    bus_after=$(dbus-send --session --print-reply --reply-timeout=3000 --dest=org.freedesktop.DBus \
        /org/freedesktop/DBus org.freedesktop.DBus.GetConnectionUnixProcessID \
        string:org.freedesktop.DBus | awk '$1 == "uint32" {print $2}')
    [[ $bus_after == "$bus_before" && $(process_identity "$bus_after") == "$bus_identity_before" ]]
    [[ $(rynctl --user show labwc.service | sed -n 's/^MainPID=//p') == "$labwc_before" ]]
    [[ $(rynctl --user show pipewire.service | sed -n 's/^MainPID=//p') == "$pipewire_before" ]]
    [[ $(rynctl --user show wireplumber.service | sed -n 's/^MainPID=//p') == "$wireplumber_before" ]]
    [[ $(process_identity "$labwc_before") == "$labwc_identity_before" ]]
    [[ $(process_identity "$pipewire_before") == "$pipewire_identity_before" ]]
    [[ $(process_identity "$wireplumber_before") == "$wireplumber_identity_before" ]]
    rynctl --user --quiet is-active labwc-session.target
    rynctl --user --quiet is-active pipewire.service
    rynctl --user --quiet is-active wireplumber.service
    wayland-info > "$XDG_RUNTIME_DIR/rynit-sddm-wayland-info-after-reexec"
    grep -q "interface: 'wl_compositor'" "$XDG_RUNTIME_DIR/rynit-sddm-wayland-info-after-reexec"
    printf 'pid1_same=1 sddm_same=1 xorg_same=1 user_manager_same=1 session_bus_same=1 labwc_same=1 pipewire_same=1 wireplumber_same=1 session=%s\n' \
        "$XDG_SESSION_ID" > "$XDG_RUNTIME_DIR/rynit-display-manager-reexec.ready"
fi
exec sleep 45
SESSION
chown ryninteractive:ryninteractive "$home/.config/labwc/autostart"
chmod 700 "$home/.config/labwc/autostart"

install -d -m755 /etc/sddm.conf.d
install -d -m755 /usr/local/share/wayland-sessions
cat > /usr/lib/rynit/rynit-sddm-test-session <<'SESSION'
#!/usr/bin/env bash
set -Eeuo pipefail
exec >>/tmp/rynit-desktop-session.log 2>&1
env | sort
exec /usr/lib/rynit/rynit-desktop-session
SESSION
chmod 755 /usr/lib/rynit/rynit-sddm-test-session
cat > /usr/local/share/wayland-sessions/rynit-sddm-test.desktop <<'DESKTOP'
[Desktop Entry]
Name=Rynit SDDM integration test session
Exec=/usr/lib/rynit/rynit-sddm-test-session
TryExec=/usr/lib/rynit/rynit-sddm-test-session
Type=Application
DESKTOP
cat > /etc/sddm.conf.d/80-rynit-display-test.conf <<'SDDM'
[General]
DisplayServer=x11
SDDM
if (( ! greeter_only )); then
    cat >> /etc/sddm.conf.d/80-rynit-display-test.conf <<'SDDM'

[Autologin]
User=ryninteractive
Session=rynit-sddm-test.desktop
Relogin=false
SDDM
fi

rynctl daemon-reload
if (( probe_sddm_prestart )); then
    if rynctl is-active sddm.service >/dev/null 2>&1; then
        echo RYNIT_DISPLAY_MANAGER_FAILED sddm-was-active-before-prestart-probe
        exit 1
    fi
    if [[ -d /run/sddm ]]; then
        rmdir /run/sddm
    else
        [[ ! -e /run/sddm ]]
    fi
    [[ ! -e /run/sddm ]]
    echo RYNIT_SDDM_PRESTART_PROBE_REMOVED path=/run/sddm
fi
rynctl start graphical.target
[[ -d /run/sddm ]]
stat -c 'RYNIT_TMPFILES_SDDM_RUNTIME uid=%u gid=%g mode=%a path=%n' /run/sddm
if (( probe_sddm_prestart )); then
    expected_uid=$(id -u sddm)
    expected_gid=$(id -g sddm)
    actual_uid=$(stat -c '%u' /run/sddm)
    actual_gid=$(stat -c '%g' /run/sddm)
    [[ $actual_uid == "$expected_uid" && $actual_gid == "$expected_gid" ]]
    echo "RYNIT_SDDM_PRESTART_READY uid=$actual_uid gid=$actual_gid mode=$(stat -c '%a' /run/sddm)"
fi
[[ $(rynctl is-active sddm.service) == active ]]
sddm_pid=$(rynctl show sddm.service | sed -n 's/^MainPID=//p')
[[ $sddm_pid =~ ^[1-9][0-9]*$ ]]

if (( greeter_only )); then
    deadline=$((SECONDS + 45))
    greeter_pid=
    xorg_pid=
    while (( SECONDS < deadline )); do
        if [[ -z $greeter_pid ]]; then
            greeter_pid=$(pgrep -f '^/usr/bin/sddm-greeter-qt6 --socket ' | head -n1 || true)
        fi
        if [[ -z $xorg_pid ]]; then
            xorg_pid=$(pgrep -f '^/usr/lib/Xorg ' | head -n1 || true)
        fi
        [[ -n $greeter_pid && -n $xorg_pid ]] && break
        sleep 0.05
    done
    [[ $greeter_pid =~ ^[1-9][0-9]*$ && $xorg_pid =~ ^[1-9][0-9]*$ ]]
    [[ $(rynctl is-active graphical.target) == active ]]
    printf 'RYNIT_DISPLAY_MANAGER_GREETER_READY sddm_pid=%s greeter_pid=%s xorg_pid=%s\n' \
        "$sddm_pid" "$greeter_pid" "$xorg_pid"
    echo RYNIT_DISPLAY_MANAGER_GREETER_TEST_COMPLETE
    rynctl poweroff
    exit
fi

uid=$(id -u ryninteractive)
runtime=/run/user/$uid
deadline=$((SECONDS + 60))
greeter_pid=
xorg_pid=
while (( SECONDS < deadline )); do
    if [[ -z $greeter_pid ]]; then
        greeter_pid=$(pgrep -x sddm-greeter | head -n1 || true)
    fi
    if [[ -z $xorg_pid ]]; then
        xorg_pid=$(pgrep -f '^/usr/lib/Xorg ' | head -n1 || true)
    fi
    [[ -s $runtime/rynit-display-manager-session.ready ]] && break
    sleep 0.05
done
[[ -n $xorg_pid && -s $runtime/rynit-display-manager-session.ready ]]
read -r session_record < "$runtime/rynit-display-manager-session.ready"
[[ $session_record == "uid=$uid session="*" wayland="* ]]
user_manager_pid=$(pgrep -u "$uid" -x rynit | head -n1)
[[ $user_manager_pid =~ ^[1-9][0-9]*$ && $(readlink "/proc/$user_manager_pid/exe") == /usr/bin/rynit ]]
session_id=$(sed -n 's/.* session=\([^ ]*\).*/\1/p' <<< "$session_record")
[[ -n $session_id && $(loginctl show-session "$session_id" -p Name --value) == ryninteractive ]]
[[ $(loginctl show-session "$session_id" -p Type --value) == wayland ]]

if (( desktop_reexec )); then
    [[ $(rynctl is-active graphical.target) == active ]]
    [[ -S /run/rynit/sockets/reexec-desktop-trigger ]]
    sddm_pid_before=$sddm_pid
    sddm_identity_before=$(process_identity "$sddm_pid_before")
    sddm_restarts_before=$(rynctl show sddm.service | sed -n 's/^NRestarts=//p')
    xorg_pid_before=$xorg_pid
    xorg_identity_before=$(process_identity "$xorg_pid_before")
    trigger_logs_before=$(rynlog -u reexec-desktop-trigger.service || true)
    [[ $trigger_logs_before != *RYNIT_DESKTOP_SYSTEM_REEXEC* ]]
    arm=/run/rynit/display-manager-reexec.arm
    rm -f "$arm" "$runtime/rynit-display-manager-reexec.ready"
    printf 'sddm=%s xorg=%s\n' "$sddm_identity_before" "$xorg_identity_before" > "$arm"
    chmod 644 "$arm"
    deadline=$((SECONDS + 60))
    while (( SECONDS < deadline )) && [[ ! -s $runtime/rynit-display-manager-reexec.ready ]]; do
        sleep 0.05
    done
    [[ -s $runtime/rynit-display-manager-reexec.ready ]]
    read -r user_reexec_result < "$runtime/rynit-display-manager-reexec.ready"
    [[ $user_reexec_result == "pid1_same=1 sddm_same=1 xorg_same=1 user_manager_same=1 session_bus_same=1 labwc_same=1 pipewire_same=1 wireplumber_same=1 session=$session_id" ]]
    sddm_pid_after=$(rynctl show sddm.service | sed -n 's/^MainPID=//p')
    sddm_restarts_after=$(rynctl show sddm.service | sed -n 's/^NRestarts=//p')
    xorg_pid_after=$(pgrep -f '^/usr/lib/Xorg ' | head -n1)
    [[ $sddm_pid_after == "$sddm_pid_before" && $sddm_restarts_after == "$sddm_restarts_before" ]]
    [[ $(process_identity "$sddm_pid_after") == "$sddm_identity_before" ]]
    [[ $xorg_pid_after == "$xorg_pid_before" ]]
    [[ $(process_identity "$xorg_pid_after") == "$xorg_identity_before" ]]
    reexec_result=$(</run/rynit/desktop-reexec-result)
    system_service_processes=$(sed -n \
        's/^pid1_same=1 system_services_same=1 system_service_processes=\([0-9][0-9]*\) dbus_system_same=1 elogind_same=1 udevd_same=1$/\1/p' \
        <<< "$reexec_result")
    [[ $system_service_processes =~ ^[0-9]+$ ]]
    (( system_service_processes >= 3 ))
    trigger_logs_after=
    for attempt in {1..40}; do
        trigger_logs_after=$(rynlog -u reexec-desktop-trigger.service || true)
        [[ $trigger_logs_after == *RYNIT_DESKTOP_SYSTEM_REEXEC* ]] && break
        sleep 0.05
    done
    trigger_log_count=$(grep -c 'RYNIT_DESKTOP_SYSTEM_REEXEC' <<< "$trigger_logs_after" || true)
    [[ $trigger_log_count == 1 ]]
fi

rynctl status graphical.target
rynlog -u sddm.service --json || true
printf 'RYNIT_DISPLAY_MANAGER_READY sddm_pid=%s greeter_pid=%s xorg_pid=%s user_manager_pid=%s session=%s pss_kib=' \
    "$sddm_pid" "${greeter_pid:-autologin}" "$xorg_pid" "$user_manager_pid" "$session_id"
awk '/^Pss:/ {print $2}' "/proc/$sddm_pid/smaps_rollup"
if (( desktop_reexec )); then
    echo RYNIT_DISPLAY_MANAGER_REEXEC_LOG_VERIFIED count="$trigger_log_count"
    printf 'RYNIT_DISPLAY_MANAGER_REEXEC_SUCCESS pid1_same=1 sddm_same=1 xorg_same=1 user_manager_same=1 session_bus_same=1 labwc_same=1 pipewire_same=1 wireplumber_same=1 system_services_same=1 system_service_processes=%s\n' \
        "$system_service_processes"
    echo RYNIT_DISPLAY_MANAGER_REEXEC_TEST_COMPLETE
else
    echo RYNIT_DISPLAY_MANAGER_TEST_COMPLETE
fi
rynctl poweroff
