#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_FISH_COMPLETIONS_TEST_FAILED setup-line=$LINENO' ERR

[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
interface=$(ip -o link show | awk -F': ' '$2 != "lo" { sub(/@.*/, "", $2); print $2; exit }')
[[ -n $interface ]]
ip link set dev "$interface" up
ip address replace 10.0.2.15/24 dev "$interface"
ip route replace default via 10.0.2.2 dev "$interface"
rm -f /etc/resolv.conf
printf 'nameserver 10.0.2.3\n' > /etc/resolv.conf
getent ahostsv4 mirror1.artixlinux.org
pacman -S --noconfirm --needed fish
fish --version
pacman -Q fish

completion=/usr/share/fish/vendor_completions.d/rynctl.fish
[[ -r $completion ]]
install -m755 /run/seed/guest-fish-completions-test.sh /usr/lib/rynit/guest-fish-completions-test

cat > /etc/rynit/system/rynctl-completion-probe.service <<'UNIT'
[Unit]
Description=Fish completion probe unit
[Service]
Type=oneshot
ExecStart=/usr/bin/true
UNIT

cat > /etc/rynit/system/rynctl-completion-probe.target <<'UNIT'
[Unit]
Description=Fish completion probe target
UNIT

cat > /etc/rynit/system/fish-completions-lab.target <<'UNIT'
[Unit]
Description=Fish completion runtime test
Requires=fish-completions-test.service
After=default.target
UNIT

cat > /etc/rynit/system/fish-completions-test.service <<'UNIT'
[Unit]
Description=Validate Fish runtime completions
Requires=default.target
After=default.target
[Service]
ExecStart=/usr/lib/rynit/guest-fish-completions-test
Console=yes
UNIT

sync
echo RYNIT_FISH_COMPLETIONS_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
