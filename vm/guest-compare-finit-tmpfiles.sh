#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_FINIT_TMPFILES_ADAPT_FAILED line=$LINENO >/dev/ttyS0' ERR

[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(</etc/os-release) == *'ID=arch'* ]]
[[ $(findmnt -n -o FSTYPE /) == ext4 ]]

# Finit 4.17's tmpfiles parser does not implement systemd path specifiers,
# ACL or file-attribute rules, or Btrfs subvolume directives. These Arch rules
# cover only private-temp cleanup, home/portable/nspawn storage, journal setup,
# and TPM ACLs, none of which are used by this empty ext4 console workload.
# Preserve each original under a non-.conf name so the change is reversible.
for name in home portables systemd-nspawn journal-nocow systemd-tmp systemd tpm2-tss-fapi; do
    config="/usr/lib/tmpfiles.d/$name.conf"
    [[ -f $config ]]
    mv -- "$config" "$config.rynlab-disabled"
done

# On ext4 q is the tmpfiles directory fallback. Preserve its /tmp and /var/tmp
# setup as ordinary directories and retain the original rule file.
config=/usr/lib/tmpfiles.d/tmp.conf
[[ -f $config && ! -L $config ]]
grep -Eq '^[[:space:]]*q[[:space:]]+' "$config"
cp -p -- "$config" "$config.rynlab-original"
sed -i -E 's/^([[:space:]]*)q([[:space:]])/\1d\2/' "$config"

sync
printf '\nRYNIT_FINIT_TMPFILES_ADAPTED disabled=home,portables,systemd-nspawn,journal-nocow,systemd-tmp,systemd,tpm2-tss-fapi q=directory\n' >/dev/ttyS0
