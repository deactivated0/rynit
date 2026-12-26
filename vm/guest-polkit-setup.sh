#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_POLKIT_TEST_FAILED setup-line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
seed=$(dirname "$0")
ip link set lo up
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
dhcpcd -4 -w -t 20 "$nic"
pacman -S --needed --noconfirm polkit
pacman -Q polkit rynit-artix
[[ $(pacman -Qqo /usr/lib/rynit/system/polkit.service) == rynit-artix ]]
useradd --no-create-home rynit-policy-test
useradd --no-create-home rynit-policy-denied
cat > /usr/share/polkit-1/actions/org.rynit.lab.policy <<'POLICY'
<?xml version="1.0" encoding="UTF-8"?>
<policyconfig>
  <action id="org.rynit.lab.probe">
    <description>Verify the isolated Rynit guest authorization path</description>
    <message>Authorization test</message>
    <defaults>
      <allow_any>no</allow_any>
      <allow_inactive>no</allow_inactive>
      <allow_active>no</allow_active>
    </defaults>
  </action>
</policyconfig>
POLICY
cat > /etc/polkit-1/rules.d/00-rynit-lab.rules <<'RULE'
polkit.addRule(function(action, subject) {
    if (action.id === "org.rynit.lab.probe" && subject.user === "rynit-policy-test") {
        return polkit.Result.YES;
    }
});
RULE
install -m755 "$seed/guest-polkit-test.sh" /usr/lib/rynit/guest-polkit-test
cat > /etc/rynit/system/polkit-lab.target <<'UNIT'
[Unit]
Description=Verify polkit in the VM
Requires=polkit-driver.service
UNIT
cat > /etc/rynit/system/polkit-driver.service <<'UNIT'
[Unit]
Description=Run guest authorization assertions
Requires=default.target polkit.service
[Service]
ExecStart=/usr/lib/rynit/guest-polkit-test
Console=yes
UNIT
rynalyze verify
sync
echo RYNIT_POLKIT_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
