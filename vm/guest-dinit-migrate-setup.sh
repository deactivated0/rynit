#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_MIGRATION_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(cat /sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(findmnt -n -o SOURCE /) == /dev/vda1 && $(blkid -s LABEL -o value /dev/vdb) == RYNIT_SEED ]]

source=/run/rynit-dinit-source
output=/run/rynit-dinit-output
environment_dir=/etc/rynit-dinit-env
mkdir -p "$source" "$output" "$environment_dir" /usr/lib/rynit
install -m755 /run/seed/rynit-migrate /usr/lib/rynit/rynit-migrate
migration_help=$(rynctl migrate --help)
[[ $migration_help == *'Usage: rynctl migrate dinit|systemd'* ]]
for unit in dinit-migrate-default dinit-migrate-explicit dinit-migrate-background dinit-migrate-environment; do
    install -m644 "/run/seed/$unit" "$source/${unit#dinit-migrate-}"
done
printf 'RYNIT_DINIT_MIGRATION_VALUE=preserved\n' > "$environment_dir/daemon.env"
chmod 600 "$environment_dir/daemon.env"

rynctl migrate dinit --source "$source" --dry-run > /run/rynit-dinit-migrate-dry-run.log
grep -F 'default -> default.service' /run/rynit-dinit-migrate-dry-run.log
grep -F 'explicit -> explicit.service' /run/rynit-dinit-migrate-dry-run.log
grep -F 'background -> background.service' /run/rynit-dinit-migrate-dry-run.log
rynctl migrate dinit --source "$source" --output "$output/native"

grep -Fx 'Restart=always' "$output/native/default.service"
grep -Fx 'RestartSec=200ms' "$output/native/default.service"
grep -Fx 'Type=exec' "$output/native/default.service"
grep -Fx 'Restart=always' "$output/native/explicit.service"
grep -Fx 'RestartSec=375ms' "$output/native/explicit.service"
grep -Fx 'Type=exec' "$output/native/explicit.service"
grep -Fx 'Type=forking' "$output/native/background.service"
grep -Fx 'PIDFile=/run/rynit-dinit-migration-background.pid' "$output/native/background.service"
grep -Fx 'RestartSec=200ms' "$output/native/background.service"
grep -Fx 'Type=oneshot' "$output/native/environment.service"
grep -Fx 'WorkingDirectory=/etc/rynit-dinit-env' "$output/native/environment.service"
grep -Fx 'User=root' "$output/native/environment.service"
grep -Fx "EnvironmentFile=$environment_dir/daemon.env" "$output/native/environment.service"

cat > /usr/lib/rynit/guest-dinit-migration-fail-default <<'SCRIPT'
#!/usr/bin/bash
/usr/bin/date +%s%N >> /run/rynit-dinit-default-starts
exit 1
SCRIPT
cat > /usr/lib/rynit/guest-dinit-migration-fail-explicit <<'SCRIPT'
#!/usr/bin/bash
/usr/bin/date +%s%N >> /run/rynit-dinit-explicit-starts
exit 1
SCRIPT
chmod 755 /usr/lib/rynit/guest-dinit-migration-fail-*
cat > /usr/lib/rynit/guest-dinit-migration-environment-probe <<'SCRIPT'
#!/usr/bin/bash
[[ $RYNIT_DINIT_MIGRATION_VALUE == preserved ]]
printf '%s:%s\n' "$RYNIT_DINIT_MIGRATION_VALUE" "$(pwd -P)" \
    > /run/rynit-dinit-migration-environment.log
SCRIPT
chmod 755 /usr/lib/rynit/guest-dinit-migration-environment-probe
install -m600 "$output/native"/*.service /etc/rynit/system/

cat > /etc/rynit/system/dinit-migrate-lab.target <<'UNIT'
[Unit]
Description=Run Dinit migration package integration checks
Requires=local-fs.service dinit-migrate-driver.service
After=local-fs.service dinit-migrate-driver.service
UNIT
cat > /etc/rynit/system/dinit-migrate-driver.service <<'UNIT'
[Unit]
Description=Verify generated Dinit migration units under system PID 1
Requires=local-fs.service
[Service]
Type=exec
ExecStart=/usr/lib/rynit/guest-dinit-migrate-test
Console=yes
TimeoutStartSec=12s
TimeoutStopSec=2s
UNIT
install -m755 /run/seed/guest-dinit-migrate-test.sh /usr/lib/rynit/guest-dinit-migrate-test
sync
echo RYNIT_DINIT_MIGRATE_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
