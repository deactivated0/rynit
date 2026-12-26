#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_DESKTOP_TEST_FAILED line=$LINENO' ERR
[[ $(</sys/class/dmi/id/product_name) == RynitLab && $(id -un) == ryninteractive ]]
[[ -n ${XDG_SESSION_ID-} && $XDG_RUNTIME_DIR == "/run/user/$EUID" && -n ${DBUS_SESSION_BUS_ADDRESS-} ]]
session_rel=$(awk -F: '$1 == "0" {print $3}' /proc/self/cgroup)
[[ $session_rel == /* && $session_rel != *..* ]]
probe=/sys/fs/cgroup$session_rel
while [[ $probe == /sys/fs/cgroup/* ]]; do
    [[ -d $probe && ! -L $probe ]]
    owner=$(stat -c '%u' "$probe")
    mode=$(stat -c '%a' "$probe")
    available=$(<"$probe/cgroup.controllers")
    enabled=$(<"$probe/cgroup.subtree_control")
    writable_procs=0
    writable_subtree=0
    can_create=0
    [[ ! -w $probe/cgroup.procs ]] || writable_procs=1
    [[ ! -w $probe/cgroup.subtree_control ]] || writable_subtree=1
    child=$probe/.rynit-cgroup-probe-$$
    if mkdir "$child" 2>/dev/null; then
        can_create=1
        rmdir "$child"
    fi
    printf 'RYNIT_SESSION_CGROUP path=%s uid=%s mode=%s controllers=%q enabled=%q writable_procs=%s writable_subtree=%s can_create=%s\n' \
        "$probe" "$owner" "$mode" "$available" "$enabled" "$writable_procs" "$writable_subtree" "$can_create"
    [[ $probe == /sys/fs/cgroup ]] && break
    probe=${probe%/*}
done
desktop_schedule=static
desktop_learn=0
desktop_gaming=0
desktop_reexec=0
for argument in $(</proc/cmdline); do
    case $argument in
        rynit.desktop-schedule=static) desktop_schedule=static ;;
        rynit.desktop-schedule=adaptive) desktop_schedule=adaptive ;;
        rynit.desktop-schedule=*) echo "RYNIT_DESKTOP_TEST_FAILED invalid-schedule=${argument#*=}"; exit 2 ;;
        rynit.desktop-learn=1) desktop_learn=1 ;;
        rynit.desktop-learn=*) echo "RYNIT_DESKTOP_TEST_FAILED invalid-learn=${argument#*=}"; exit 2 ;;
        rynit.desktop-gaming=1) desktop_gaming=1 ;;
        rynit.desktop-gaming=*) echo "RYNIT_DESKTOP_TEST_FAILED invalid-gaming=${argument#*=}"; exit 2 ;;
        rynit.desktop-reexec=1) desktop_reexec=1 ;;
        rynit.desktop-reexec=*) echo "RYNIT_DESKTOP_TEST_FAILED invalid-reexec=${argument#*=}"; exit 2 ;;
    esac
done
export RYNIT_USER_SCHEDULE=$desktop_schedule RYNIT_USER_LEARN=$desktop_learn
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_HEADLESS_OUTPUTS=1
export LABWC_UPDATE_ACTIVATION_ENV=0 XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=labwc
unset WAYLAND_DISPLAY
[[ -x /usr/lib/rynit/rynit-desktop-session && -f /usr/share/wayland-sessions/rynit-labwc.desktop ]]
grep -qx 'Exec=/usr/lib/rynit/rynit-desktop-session' /usr/share/wayland-sessions/rynit-labwc.desktop
config_home=${XDG_CONFIG_HOME:-$HOME/.config}
config=$config_home/rynit/user
install -d -m700 "$config"
# The disposable scheduler-training guest reuses this account across boots.
# Restore only the package-owned test units so a previous rynctl edit/reload
# run cannot change the next boot's graph or make the assertions non-repeatable.
for unit in labwc.service quickshell.service pipewire.service; do
    packaged=/usr/share/rynit/user/$unit
    [[ ! -f $packaged ]] || install -m600 "$packaged" "$config/$unit"
done
rm -f "$config/wayland-probe.service" "$config/desktop-test.target" \
      "$config/desktop-test-marker.service"
cat > "$config/labwc.service" <<UNIT
[Unit]
Description=User override preserved by Rynit desktop launcher

[Service]
Type=notify
ExecStart=/usr/bin/env WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_HEADLESS_OUTPUTS=1 LABWC_UPDATE_ACTIVATION_ENV=0 XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR WAYLAND_DISPLAY=wayland-0 /usr/bin/labwc --startup '/usr/lib/rynit/rynit-service-ready wayland'
TimeoutStartSec=60s
TimeoutStopSec=8s
UNIT
private_bus=
cleanup_private_bus() {
    if [[ -n $private_bus ]]; then
        rynctl --user exit 2>/dev/null || true
        kill -TERM "$private_bus" 2>/dev/null || true
        wait "$private_bus" || true
    fi
}
trap cleanup_private_bus EXIT
outer_bus=$DBUS_SESSION_BUS_ADDRESS
env -u DBUS_SESSION_BUS_ADDRESS /usr/lib/rynit/rynit-desktop-session &
private_bus=$!
startup_diagnostic=$XDG_RUNTIME_DIR/rynit-labwc-startup-diagnostic
(
    labwc_pid=
    for attempt in {1..50}; do
        labwc_pid=$(pgrep -u "$EUID" -xo labwc || true)
        [[ -n $labwc_pid ]] && break
        sleep .05
    done
    cat "$config/labwc.service"
    if [[ -n $labwc_pid ]]; then
        ps -p "$labwc_pid" -o pid,ppid,stat,args
        printf 'labwc_wchan='; cat "/proc/$labwc_pid/wchan" 2>&1 || true
        printf 'labwc_syscall='; cat "/proc/$labwc_pid/syscall" 2>&1 || true
        readlink "/proc/$labwc_pid/exe" 2>&1 || true
        grep -E '^(State|SigPnd|ShdPnd|Threads):' "/proc/$labwc_pid/status" 2>&1 || true
        tr '\0' '\n' < "/proc/$labwc_pid/environ" | grep -E '^(HOME|XDG_RUNTIME_DIR|WAYLAND_DISPLAY|WLR_BACKENDS|WLR_RENDERER|WLR_HEADLESS_OUTPUTS|LABWC_UPDATE_ACTIVATION_ENV)=' || true
        ls -l "/proc/$labwc_pid/fd" 2>&1 || true
    else
        echo 'labwc process was not present during startup'
    fi
    find "$XDG_RUNTIME_DIR" -maxdepth 1 -type s -printf '%f\n' 2>/dev/null | sort
) > "$startup_diagnostic" 2>&1 &
diagnostic_job=$!
if ! timeout 75 bash -c 'until rynctl --user --quiet is-active labwc-desktop.target 2>/dev/null && rynctl --user --quiet is-active polkit-agent.service 2>/dev/null; do sleep .05; done'; then
    wait "$diagnostic_job" || true
    cat "$startup_diagnostic" 2>&1 || true
    rynctl --user list-units --all 2>&1 || true
    rynctl --user status 2>&1 || true
    rynctl --user status labwc.service 2>&1 || true
    rynctl --user show labwc.service 2>&1 || true
    rynctl --user status wireplumber-ready.service 2>&1 || true
    rynctl --user status polkit-agent.service 2>&1 || true
    rynctl --user show polkit-agent.service 2>&1 || true
    if [[ -x /usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1 ]]; then
        echo RYNIT_DESKTOP_POLKIT_AGENT_BINARY=present
    else
        echo RYNIT_DESKTOP_POLKIT_AGENT_BINARY=missing
    fi
    rynlog --user -u labwc.service 2>&1 || true
    rynlog --user -u wireplumber-ready.service 2>&1 || true
    rynlog --user 2>&1 || true
    echo RYNIT_DESKTOP_TEST_FAILED private-session-bus
    exit 1
fi
kill "$diagnostic_job" 2>/dev/null || true
wait "$diagnostic_job" 2>/dev/null || true
rm -f "$startup_diagnostic"
echo RYNIT_DESKTOP_PRIVATE_BUS_READY
rynctl --user exit
wait "$private_bus"
private_bus=
[[ ! -S $XDG_RUNTIME_DIR/rynit/control ]]
export DBUS_SESSION_BUS_ADDRESS=$outer_bus
cmp -s /usr/share/rynit/user/pipewire.service "$config/pipewire.service"
cat > "$config/desktop-test.target" <<'UNIT'
[Unit]
Description=Verify the installed desktop profile
Requires=desktop-test-marker.service
UNIT
cat > "$config/desktop-test-marker.service" <<'UNIT'
[Unit]
Description=Signal desktop test readiness
Requires=labwc-desktop.target

[Service]
Type=oneshot
ExecStart=/usr/bin/bash -c 'echo ready > "$XDG_RUNTIME_DIR/rynit-desktop-test.ready"'
TimeoutStartSec=4s
UNIT
fifo=$XDG_RUNTIME_DIR/rynit-desktop-test.ready
mkfifo -m600 "$fifo"
exec {notification}<>"$fifo"
/usr/lib/rynit/rynit-desktop-session desktop-test.target &
manager=$!
private_bus=
cleanup() {
    if [[ -n $private_bus ]]; then
        rynctl --user exit 2>/dev/null || true
        kill -TERM "$private_bus" 2>/dev/null || true
        wait "$private_bus" || true
    fi
    if [[ -n $manager ]]; then
        kill -TERM "$manager" 2>/dev/null || true
        wait "$manager" || true
    fi
    rm -f "$fifo"
}
trap cleanup EXIT
if ! IFS= read -r -t 20 -u "$notification" marker || [[ $marker != ready ]]; then
    rynctl --user list-units --all || true
    rynlog --user || true
    echo RYNIT_DESKTOP_TEST_FAILED graphical-readiness
    exit 1
fi
rynctl --user --quiet start desktop-test.target
rynctl --user --quiet is-active labwc-session.target
rynctl --user --quiet is-active polkit-agent.service
if (( desktop_learn )); then
    # daemon-reload below intentionally invalidates samples from the old unit
    # graph, so persist this boot's timings while they still match the graph
    # that reached desktop-test.target readiness.
    training=$(rynalyze --user learn)
    [[ $training =~ ^Recorded\ [1-9][0-9]*\ startup\ durations\ for\ desktop-test\.target\ \( ]]
    printf 'RYNIT_DESKTOP_SCHEDULER_PROFILE %s\n' "$training"
fi
cmp -s /usr/share/rynit/user/quickshell.service "$config/quickshell.service"
grep -qx 'ExecStart=/usr/bin/qs' "$config/quickshell.service"
quickshell_config=${XDG_CONFIG_HOME:-$HOME/.config}/quickshell/shell.qml
install -d -m700 "${quickshell_config%/*}"
cat > "$quickshell_config" <<'QML'
import Quickshell
import QtQuick

PanelWindow {
    anchors {
        top: true
        left: true
        right: true
    }
    implicitHeight: 32
    color: "#20232a"

    Text {
        anchors.centerIn: parent
        text: "Rynit Artix desktop test"
        color: "white"
    }

    Component.onCompleted: console.log("RYNIT_QUICKSHELL_WAYLAND_READY")
}
QML
cat > "$config/wayland-probe.service" <<'UNIT'
[Unit]
Description=Verify Wayland protocol discovery through the user manager
Requires=labwc.service
After=labwc.service

[Service]
Type=oneshot
RemainAfterExit=yes
Environment=WAYLAND_DISPLAY=wayland-0
ExecStart=/usr/bin/bash -ec 'wayland-info > "$XDG_RUNTIME_DIR/rynit-wayland-info"'
TimeoutStartSec=5s
UNIT
editor="$XDG_RUNTIME_DIR/rynctl-test-editor"
cat > "$editor" <<'EDITOR'
#!/usr/bin/sh
case ${1##*/} in
    labwc.service)
        printf '\n# Edited through rynctl edit integration test\n' >> "$1"
        ;;
    quickshell.service)
        printf '\nEnvironment=WAYLAND_DISPLAY=wayland-0\nEnvironment=XDG_SESSION_TYPE=wayland\nEnvironment=QT_QPA_PLATFORM=wayland\nEnvironment=QT_QUICK_BACKEND=software\nEnvironment=QSG_RHI_BACKEND=software\n' >> "$1"
        ;;
    *)
        exit 2
        ;;
esac
EDITOR
chmod 700 "$editor"
unset VISUAL
EDITOR="$editor" rynctl --user edit labwc
grep -qx '# Edited through rynctl edit integration test' "$config/labwc.service"
EDITOR="$editor" rynctl --user edit quickshell
grep -qx 'Environment=QT_QUICK_BACKEND=software' "$config/quickshell.service"
rynctl --user daemon-reload
rynctl --user enable --now wayland-probe 2>&1
rynctl --user status wayland-probe.service | grep -F 'Active: active'
rynctl --user show wayland-probe.service | grep -Fx 'ActiveState=active'
test -s "$XDG_RUNTIME_DIR/rynit-wayland-info"
rynctl --user --quiet is-active wayland-probe.service
info=$XDG_RUNTIME_DIR/rynit-wayland-info
for interface in wl_compositor xdg_wm_base wl_output; do
    grep -F "interface: '$interface'" "$info"
done
echo RYNIT_USER_WAYLAND_PROBE_READY
rynctl --user disable --now wayland-probe.service
! rynctl --user --quiet is-active wayland-probe.service
[[ -x /usr/bin/qs ]]
rynctl --user enable --now quickshell.service 2>&1
rynctl --user --quiet is-active quickshell.service
quickshell_executable=$(readlink -f /usr/bin/qs)
quickshell_pid=
quickshell_actual=
quickshell_ready=0
for attempt in {1..100}; do
    quickshell_pid=$(rynctl --user show quickshell.service 2>/dev/null |
        sed -n 's/^MainPID=//p' | tr -d '\r' || true)
    if [[ $quickshell_pid =~ ^[1-9][0-9]*$ ]]; then
        quickshell_actual=$(readlink "/proc/$quickshell_pid/exe" 2>/dev/null || true)
        if [[ $quickshell_actual == "$quickshell_executable" ]]; then
            quickshell_ready=1
            break
        fi
    fi
    sleep 0.02
done
if (( ! quickshell_ready )); then
    rynctl --user status quickshell.service || true
    rynctl --user show quickshell.service || true
    rynlog --user -u quickshell.service || true
    ps -u "$EUID" -o pid,ppid,stat,args || true
    printf 'RYNIT_DESKTOP_QUICKSHELL_DIAGNOSTIC pid=%q expected_exe=%q actual_exe=%q\n' \
        "$quickshell_pid" "$quickshell_executable" \
        "$quickshell_actual"
    echo RYNIT_DESKTOP_TEST_FAILED quickshell-process
    exit 1
fi
quickshell_deadline=$((SECONDS + 15))
until rynlog --user -u quickshell.service 2>/dev/null | grep -Fq RYNIT_QUICKSHELL_WAYLAND_READY; do
    if (( SECONDS >= quickshell_deadline )); then
        rynctl --user status quickshell.service || true
        rynlog --user -u quickshell.service || true
        echo RYNIT_DESKTOP_TEST_FAILED quickshell-readiness
        exit 1
    fi
    sleep .05
done
echo RYNIT_QUICKSHELL_WAYLAND_READY
rynctl --user disable --now quickshell.service
! rynctl --user --quiet is-active quickshell.service
scheduler_status=$(rynctl --user status | sed -n 's/^Scheduling: \([a-z]*\) (\([0-9]*\) estimates)$/\1 \2/p')
read -r scheduler_policy scheduler_estimates <<< "$scheduler_status"
[[ $scheduler_policy == "$desktop_schedule" && $scheduler_estimates =~ ^[0-9]+$ ]]
printf 'RYNIT_DESKTOP_SCHEDULER policy=%s estimates=%s\n' "$scheduler_policy" "$scheduler_estimates"
agent_pid=$(rynctl --user show polkit-agent.service | sed -n 's/^MainPID=//p')
[[ $agent_pid =~ ^[1-9][0-9]*$ && $(readlink "/proc/$agent_pid/exe") == /usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1 ]]
grep -qx 'Description=User override preserved by Rynit desktop launcher' "$config/labwc.service"
export WAYLAND_DISPLAY=wayland-0
wpctl status > "$XDG_RUNTIME_DIR/rynit-wpctl-status"
grep 'WirePlumber' "$XDG_RUNTIME_DIR/rynit-wpctl-status"
dbus-send --system --print-reply --reply-timeout=3000 \
    --dest=org.freedesktop.RealtimeKit1 /org/freedesktop/RealtimeKit1 \
    org.freedesktop.DBus.Peer.Ping > "$XDG_RUNTIME_DIR/rynit-rtkit-ping"
echo RYNIT_RTKIT_DBUS_READY
pipewire_logs=$(rynlog --user -u pipewire.service)
if grep -Eq 'RTKit error|RTKit does not give us' <<< "$pipewire_logs"; then
    printf '%s\n' "$pipewire_logs"
    echo RYNIT_DESKTOP_TEST_FAILED pipewire-realtimekit
    exit 1
fi
if (( desktop_gaming )); then
    rynctl gaming on
    rynctl gaming profile performance
    game_probe=$XDG_RUNTIME_DIR/rynit-game-probe
    cat > "$game_probe" <<'PROBE'
#!/usr/bin/bash
set -Eeuo pipefail
[[ ${XDG_SESSION_TYPE-} == wayland && ${XDG_CURRENT_DESKTOP-} == labwc ]]
[[ -n ${WAYLAND_DISPLAY-} && -S $XDG_RUNTIME_DIR/$WAYLAND_DISPLAY ]]
[[ -n ${RYNIT_GAMING_CGROUP-} && $RYNIT_GAMING_CGROUP == /sys/fs/cgroup/rynit/gaming-* ]]
relative=$(awk -F: '$1 == "0" {print $3}' /proc/self/cgroup)
[[ $relative == /rynit/gaming-*/rynit-game-* ]]
group=/sys/fs/cgroup$relative
[[ $(<"$group/cpu.weight") == 300 ]]
grep -qx 'default 200' "$group/io.weight"
printf 'RYNIT_DESKTOP_GAMING_PROBE cgroup=%s cpu=%s io=%s wayland=%s\n' \
    "$relative" "$(<"$group/cpu.weight")" "$(<"$group/io.weight")" "$WAYLAND_DISPLAY"
PROBE
    chmod 700 "$game_probe"
    rynctl gaming run --game desktop-probe -- "$game_probe"
    deadline=$((SECONDS + 5))
    while rynctl --system --quiet is-active gaming-control.service 2>/dev/null \
        || compgen -G '/sys/fs/cgroup/rynit/gaming-*' >/dev/null; do
        (( SECONDS < deadline ))
        sleep .05
    done
    echo RYNIT_DESKTOP_GAMING_CLEANUP_COMPLETE
    rynctl gaming off
fi
desktop_graph=$(rynalyze --user --json time)
printf 'RYNIT_DESKTOP_GRAPH %s\n' "$desktop_graph"
echo RYNIT_DESKTOP_READY
if [[ -f $HOME/rynit-audio-probe.wav ]]; then
    sink=
    deadline=$((SECONDS + 10))
    until [[ $sink == alsa_output.* ]]; do
        (( SECONDS < deadline ))
        sink=$(wpctl inspect @DEFAULT_AUDIO_SINK@ 2>/dev/null |
            sed -n 's/.*node\.name = "\([^"]*\)"/\1/p') || true
        if [[ $sink != alsa_output.* ]]; then sleep .05; fi
    done
    echo "RYNIT_DESKTOP_AUDIO_SINK $sink"
    timeout 10 pw-play --target "$sink" "$HOME/rynit-audio-probe.wav"
    echo RYNIT_DESKTOP_AUDIO_PLAYED
fi
service_pid() {
    rynctl --user show "$1" | sed -n 's/^MainPID=//p'
}

bus_pid=$(dbus-send --session --print-reply --reply-timeout=3000 --dest=org.freedesktop.DBus \
    /org/freedesktop/DBus org.freedesktop.DBus.GetConnectionUnixProcessID \
    string:org.freedesktop.DBus | awk '$1 == "uint32" {print $2}')
if (( desktop_reexec )); then
    pid1_starttime() {
        local stat remainder
        local -a fields
        stat=$(</proc/1/stat)
        remainder=${stat##*) }
        read -r -a fields <<< "$remainder"
        [[ ${#fields[@]} -gt 19 ]] || return 1
        printf '%s\n' "${fields[19]}"
    }
    [[ -S /run/rynit/sockets/reexec-desktop-trigger ]]
    pid1_before=$(pid1_starttime)
    manager_before=$manager
    bus_before=$bus_pid
    labwc_before=$(service_pid labwc.service)
    pipewire_before=$(service_pid pipewire.service)
    wireplumber_before=$(service_pid wireplumber.service)
    reply=$(/usr/lib/rynit/lab-fixture socket-client unix-datagram \
        /run/rynit/sockets/reexec-desktop-trigger)
    if [[ $reply != pid1-reexec-ok ]]; then
        printf 'RYNIT_DESKTOP_REEXEC_REPLY %s\n' "$reply"
        if [[ -r /run/rynit/desktop-reexec-error ]]; then
            sed 's/^/RYNIT_DESKTOP_REEXEC_ERROR /' /run/rynit/desktop-reexec-error
        fi
        rynctl --system status reexec-desktop-trigger.service || true
        rynlog -u reexec-desktop-trigger.service || true
        exit 1
    fi
    reexec_result=$(</run/rynit/desktop-reexec-result)
    system_service_processes=$(sed -n \
        's/^pid1_same=1 system_services_same=1 system_service_processes=\([0-9][0-9]*\) dbus_system_same=1 elogind_same=1 udevd_same=1$/\1/p' \
        <<< "$reexec_result")
    [[ $system_service_processes =~ ^[0-9]+$ ]]
    (( system_service_processes >= 3 ))
    pid1_after=$(pid1_starttime)
    manager_after=$manager
    bus_after=$(dbus-send --session --print-reply --reply-timeout=3000 --dest=org.freedesktop.DBus \
        /org/freedesktop/DBus org.freedesktop.DBus.GetConnectionUnixProcessID \
        string:org.freedesktop.DBus | awk '$1 == "uint32" {print $2}')
    labwc_after=$(service_pid labwc.service)
    pipewire_after=$(service_pid pipewire.service)
    wireplumber_after=$(service_pid wireplumber.service)
    [[ $pid1_before == "$pid1_after" ]]
    [[ $manager_before == "$manager_after" && $bus_before == "$bus_after" ]]
    [[ $labwc_before == "$labwc_after" && $pipewire_before == "$pipewire_after" ]]
    [[ $wireplumber_before == "$wireplumber_after" ]]
    printf 'RYNIT_DESKTOP_REEXEC_SUCCESS pid1_same=1 user_manager_same=1 dbus_same=1 labwc_same=1 pipewire_same=1 wireplumber_same=1 system_services_same=1 system_service_processes=%s dbus_system_same=1 elogind_same=1 udevd_same=1\n' \
        "$system_service_processes"
fi
declare -A profile_pids=(
    [rynit]="$manager" [dbus]="$bus_pid" [labwc]="$(service_pid labwc.service)"
    [pipewire]="$(service_pid pipewire.service)" [wireplumber]="$(service_pid wireplumber.service)"
)
roles=(rynit dbus labwc pipewire wireplumber)
if [[ $agent_pid =~ ^[1-9][0-9]*$ ]]; then
    profile_pids[polkit-agent]=$agent_pid
    roles+=(polkit-agent)
fi
for role in "${roles[@]}"; do
    pid=${profile_pids[$role]}
    [[ $pid =~ ^[1-9][0-9]*$ ]]
    rss_pss=$(awk '/^Rss:/ {rss=$2} /^Pss:/ {pss=$2} END {if (!rss || !pss) exit 1; print rss, pss}' "/proc/$pid/smaps_rollup")
    threads=$(awk '/^Threads:/ {print $2}' "/proc/$pid/status")
    read -r rss pss <<< "$rss_pss"
    printf 'RYNIT_DESKTOP_RESOURCE role=%s pid=%s rss_kib=%s pss_kib=%s threads=%s\n' "$role" "$pid" "$rss" "$pss" "$threads"
done
echo RYNIT_DESKTOP_SHUTDOWN_BEGIN
rynctl --user exit
wait "$manager"
manager=
[[ ! -S $XDG_RUNTIME_DIR/$WAYLAND_DISPLAY && ! -S $XDG_RUNTIME_DIR/pipewire-0 && ! -S $XDG_RUNTIME_DIR/rynit/control ]]
echo RYNIT_DESKTOP_TEST_COMPLETE
