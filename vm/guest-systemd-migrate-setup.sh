#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_MIGRATION_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(cat /sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(findmnt -n -o SOURCE /) == /dev/vda1 && $(blkid -s LABEL -o value /dev/vdb) == RYNIT_SEED ]]

# Python is a test-only client for the migrated Unix stream socket. Keep it
# out of Rynit's runtime dependencies and install it only in this disposable
# guest when the minimal Artix base does not already provide it.
if ! pacman -Q python >/dev/null 2>&1; then
    ip link set lo up
    nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
    [[ -n $nic ]]
    dhcpcd -4 -w -t 20 "$nic"
    pacman -Syu --noconfirm --needed python
    dhcpcd -4 -x "$nic" || true
fi
python3 --version
install -m755 /run/seed/rynit-migrate /usr/lib/rynit/rynit-migrate
migration_help=$(rynctl migrate --help)
[[ $migration_help == *'Usage: rynctl migrate dinit|systemd'* ]]

source=/run/rynit-systemd-source
output=/run/rynit-systemd-output
mkdir -p "$source" "$output"
install -m644 /run/seed/systemd-migrate-echo.service "$source/echo.service"
install -m644 /run/seed/systemd-migrate-echo.socket "$source/echo.socket"
cat > "$source/retained-oneshot.service" <<'UNIT'
[Unit]
Description=Systemd migrated retained oneshot with an explicit stop hook

[Service]
Type=oneshot
ExecStart=/usr/bin/touch /run/migrate-retained-started
ExecStop=/usr/bin/touch /run/migrate-retained-stopped
RemainAfterExit=yes
UNIT
cat > "$source/default-oneshot.service" <<'UNIT'
[Unit]
Description=Systemd migrated default oneshot lifecycle

[Service]
Type=oneshot
ExecStart=/usr/bin/touch /run/migrate-default-started
UNIT
cat > "$source/mainpid-stop.service" <<'UNIT'
[Unit]
Description=Systemd migrated main PID stop interpolation

[Service]
Type=exec
ExecStart=/usr/bin/sleep 30
ExecStop=/usr/bin/kill -TERM ${MAINPID}
UNIT

for event in timer path; do
    cat > "$source/migrate-$event.service" <<UNIT
[Service]
Type=exec
ExecStart=/usr/bin/touch /run/migrate-$event-fired
UNIT
done
cat > "$source/migrate-timer.timer" <<'UNIT'
[Timer]
OnActiveSec=250ms
UNIT
cat > "$source/migrate-input.path" <<'UNIT'
[Path]
PathExists=/run/migrate-input
Unit=migrate-path.service
UNIT
rynctl migrate systemd --source "$source" --dry-run > /run/rynit-systemd-migrate-dry-run.log
grep -F 'echo.service -> echo.service' /run/rynit-systemd-migrate-dry-run.log
grep -F 'echo.socket -> echo.socket' /run/rynit-systemd-migrate-dry-run.log
grep -F 'retained-oneshot.service -> retained-oneshot.service' /run/rynit-systemd-migrate-dry-run.log
rynctl migrate systemd --source "$source" --output "$output/native"
grep -Fx 'Type=exec' "$output/native/echo.service"
grep -Fx 'ExecStart=/usr/bin/cat' "$output/native/echo.service"
grep -Fx 'ListenStream=unix:systemd-migrate-echo' "$output/native/echo.socket"
grep -Fx 'Accept=yes' "$output/native/echo.socket"
grep -Fx 'Service=echo.service' "$output/native/echo.socket"
grep -Fx 'SocketMode=0600' "$output/native/echo.socket"
grep -Fx 'Backlog=8' "$output/native/echo.socket"
grep -Fx 'RemainAfterExit=yes' "$output/native/retained-oneshot.service"
grep -Fx 'ExecStop=/usr/bin/touch /run/migrate-retained-stopped' "$output/native/retained-oneshot.service"
grep -Fx 'ExecStop=/usr/bin/kill -TERM ${MAINPID}' "$output/native/mainpid-stop.service"
install -m644 "$output/native"/*.service "$output/native"/*.socket "$output/native"/*.timer "$output/native"/*.path /etc/rynit/system/

cat > /etc/rynit/system/systemd-migrate-lab.target <<'UNIT'
[Unit]
Description=Run systemd socket migration integration checks
Requires=local-fs.service systemd-migrate-driver.service echo.socket
After=local-fs.service systemd-migrate-driver.service echo.socket
UNIT
cat > /etc/rynit/system/systemd-migrate-driver.service <<'UNIT'
[Unit]
Description=Connect to a migrated systemd Accept=yes stream socket
Requires=local-fs.service
[Service]
Type=exec
ExecStart=/usr/lib/rynit/guest-systemd-migrate-test
Console=yes
TimeoutStartSec=10s
TimeoutStopSec=2s
UNIT
install -m755 /run/seed/guest-systemd-migrate-test.sh /usr/lib/rynit/guest-systemd-migrate-test
sync
echo RYNIT_SYSTEMD_MIGRATE_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
