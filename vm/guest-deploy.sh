#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_DEPLOY_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(cat /sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(findmnt -n -o SOURCE /) == /dev/vda1 && $(blkid -s LABEL -o value /dev/vda1) == RYNIT_ARTIX ]]
[[ $(blkid -s LABEL -o value /dev/vdb) == RYNIT_SEED ]]
seed=/run/rynit-seed
mkdir -p "$seed"
mount -t ext4 -o ro,noload,nodev,nosuid,noexec /dev/vdb "$seed"
built=0
remove_unowned_legacy_core_binaries() {
    for path in /usr/bin/rynit /usr/bin/rynctl /usr/bin/rynlog /usr/bin/rynlogd /usr/bin/rynalyze; do
        if [[ -e "$path" || -L "$path" ]] && ! pacman -Qo "$path" >/dev/null 2>&1; then
            rm -- "$path"
        fi
    done
}
if [[ -f "$seed/fixtures-only" ]]; then
    if [[ -f "$seed/reexec-test-binary" ]]; then
        install -m755 "$seed/bin/rynit" /usr/bin/rynit
    fi
    pacman -Q rynit rynit-tools rynit-services
elif [[ -f "$seed/optional-packages-only" ]]; then
    shopt -s nullglob
    packages=("$seed"/packages/*.pkg.tar.zst)
    ((${#packages[@]} >= 1))
    pacman -U --noconfirm "${packages[@]}"
    pacman -Q rynit rynit-tools rynit-services
    for package in "${packages[@]}"; do
        package_info=$(pacman -Qp "$package")
        name=${package_info%% *}
        pacman -Q "$name"
    done
    built=1
elif [[ -f "$seed/packages-only" ]]; then
    shopt -s nullglob
    packages=("$seed"/packages/*.pkg.tar.zst)
    ((${#packages[@]} >= 3))
    # Earlier binary-only lab deployments may have left core executables and
    # service definitions outside pacman's ownership database. Replace only
    # those known legacy files; retain package-owned files so genuine conflicts
    # still fail instead of being hidden.
    remove_unowned_legacy_core_binaries
    pacman -U --noconfirm --overwrite '/usr/lib/rynit/*' "${packages[@]}"
    pacman -Q rynit rynit-tools rynit-services
    built=1
elif [[ -f "$seed/artix-package-only" ]]; then
    bash "$seed/guest-artix-package-rebuild.sh" "$seed"
    built=1
elif [[ -f "$seed/build-in-guest" ]]; then
    bash "$seed/guest-build.sh" "$seed"
    built=1
else
    install -d /usr/lib/rynit /usr/lib/rynit/system
    install -m755 "$seed/bin/"{rynit,rynctl,rynlog,rynlogd,rynalyze} /usr/bin/
    install -m755 "$seed/bin/"{rynit-hostname,rynit-mount,rynit-fsck} /usr/lib/rynit/
    install -m644 "$seed/system/"* /usr/lib/rynit/system/
fi
if [[ -f $seed/guest-install-desktop.sh ]]; then
    bash "$seed/guest-install-desktop.sh"
    built=1
fi
if [[ -d $seed/compare ]]; then
    [[ -x /usr/bin/dinit ]]
    pacman -Q dinit rynit
    if [[ -f "$seed/build-in-guest" ]]; then
        [[ -x /usr/lib/rynit/compare-boot ]]
        install -m755 "$seed/guest-compare-init.sh" /usr/lib/rynit/
    else
        install -m755 "$seed/bin/compare-boot" "$seed/guest-compare-init.sh" /usr/lib/rynit/
    fi
    cp -r "$seed/compare" /usr/lib/rynit/
    if [[ -f "$seed/compare-target-cpu" ]]; then
        target_cpu=$(<"$seed/compare-target-cpu")
        [[ $target_cpu == znver2 && -x /run/rynit-compare-candidate/rynit ]]
        install -d -m755 /usr/lib/rynit/compare/candidate
        install -m755 /run/rynit-compare-candidate/rynit /usr/lib/rynit/compare/candidate/rynit
        printf 'RYNIT_COMPARE_CANDIDATE_STAGED target_cpu=%s portable_sha256=%s candidate_sha256=%s\n' \
            "$target_cpu" "$(sha256sum /usr/bin/rynit | awk '{print $1}')" \
            "$(sha256sum /usr/lib/rynit/compare/candidate/rynit | awk '{print $1}')"
    fi
    rynalyze verify --config /usr/lib/rynit/compare/rynit
    for setup in "$seed"/guest-compare-{s6,openrc,runit}.sh; do
        if [[ -f $setup ]]; then
            bash "$setup"
            built=1
        fi
    done
    if [[ -f "$seed/desktop-openrc" ]]; then
        [[ -f "$seed/guest-openrc-desktop-setup.sh" && -f "$seed/guest-openrc-desktop-init.sh" ]]
        bash "$seed/guest-openrc-desktop-setup.sh" "$seed/guest-openrc-desktop-init.sh"
        built=1
    fi
    if [[ -f "$seed/desktop-s6" ]]; then
        [[ -f "$seed/guest-s6-desktop-setup.sh" && -f "$seed/guest-s6-desktop-init.sh" ]]
        install -m755 "$seed/guest-s6-desktop-init.sh" /usr/lib/rynit/guest-s6-desktop-init
        bash "$seed/guest-s6-desktop-setup.sh"
        built=1
    fi
    if [[ -f "$seed/desktop-runit" ]]; then
        [[ -f "$seed/guest-runit-desktop-setup.sh" && -f "$seed/guest-runit-desktop-init.sh" ]]
        install -m755 "$seed/guest-runit-desktop-init.sh" /usr/lib/rynit/guest-runit-desktop-init
        bash "$seed/guest-runit-desktop-setup.sh"
        built=1
    fi
    if [[ -x /usr/lib/rynit/compare/candidate/rynit ]]; then
        sha256sum /usr/bin/rynit /usr/lib/rynit/compare/candidate/rynit
    fi
    if [[ -f "$seed/compare-allocator" ]]; then
        allocator=$(<"$seed/compare-allocator")
        [[ $allocator == mimalloc-secure && -x /run/rynit-compare-candidate/rynit ]]
        install -d -m755 /usr/lib/rynit/compare/candidate
        install -m755 /run/rynit-compare-candidate/rynit /usr/lib/rynit/compare/candidate/rynit
        default_sha=$(sha256sum /usr/bin/rynit | awk '{print $1}')
        candidate_sha=$(sha256sum /usr/lib/rynit/compare/candidate/rynit | awk '{print $1}')
        printf 'RYNIT_COMPARE_ALLOCATOR_CANDIDATE_STAGED allocator=%s default_sha256=%s candidate_sha256=%s\n' \
            "$allocator" "$default_sha" "$candidate_sha"
    fi
fi
install -d -m755 /etc/rynit/system
if [[ -f "$seed/fixture-reexec-system-units" ]]; then
    for name in reexec-empty.target reexec-live.target reexec-live.service reexec-multi.target \
        reexec-live-simple.service reexec-notify.target reexec-live-notify.service; do
        [[ -f "$seed/system/$name" ]]
        install -m644 "$seed/system/$name" "/etc/rynit/system/$name"
    done
fi
if [[ -f "$seed/build-in-guest" ]]; then
    for fixture in lab-fixture schedule-work pam-session; do
        [[ -x "/usr/lib/rynit/$fixture" ]]
    done
else
    for fixture in lab-fixture schedule-work pam-session; do
        staged="$seed/bin/$fixture"
        installed="/usr/lib/rynit/$fixture"
        if [[ -x $staged ]]; then
            install -m755 "$staged" "$installed"
        elif [[ ! -x $installed ]]; then
            echo "missing guest fixture $fixture; refresh it with --build-in-guest" >&2
            exit 1
        fi
    done
fi
install -m755 "$seed/guest-display-manager.sh" /usr/lib/rynit/guest-display-manager
# Keep the console usable even if this diagnostic marker fails to start.
cat > /etc/dinit.d/rynit-recovery-marker <<'CONF'
type = scripted
command = /usr/lib/rynit/lab-fixture recovery-marker
depends-on = login.target
start-timeout = 2
stop-timeout = 1
CONF
cat > /etc/dinit.d/rynit-recovery-console <<'CONF'
type = process
command = /usr/bin/agetty --keep-baud 115200 ttyS0 vt220
depends-on = login.target
waits-for = rynit-recovery-marker
restart = true
CONF
install -m755 "$seed/guest-smoke.sh" /usr/lib/rynit/guest-smoke
install -m755 "$seed/guest-logging.sh" /usr/lib/rynit/guest-logging
install -m755 "$seed/guest-schedule.sh" /usr/lib/rynit/guest-schedule
install -m755 "$seed/guest-activation.sh" /usr/lib/rynit/guest-activation
install -m755 "$seed/guest-socket.sh" /usr/lib/rynit/guest-socket
install -m755 "$seed/guest-mount.sh" /usr/lib/rynit/guest-mount
install -m755 "$seed/guest-automount.sh" /usr/lib/rynit/guest-automount
install -m755 "$seed/guest-forking.sh" /usr/lib/rynit/guest-forking
install -m755 "$seed/guest-fstab-setup.sh" /usr/lib/rynit/guest-fstab-setup
install -m755 "$seed/guest-fstab.sh" /usr/lib/rynit/guest-fstab
install -m755 "$seed/guest-artix.sh" /usr/lib/rynit/guest-artix
install -m755 "$seed/guest-session.sh" /usr/lib/rynit/guest-session
install -m755 "$seed/guest-restart-policies.sh" /usr/lib/rynit/guest-restart-policies
install -m755 "$seed/guest-reexec-calendar.sh" /usr/lib/rynit/guest-reexec-calendar.sh
install -m755 "$seed/guest-reexec-path-setup.sh" /usr/lib/rynit/guest-reexec-path-setup.sh
install -m755 "$seed/guest-reexec-path.sh" /usr/lib/rynit/guest-reexec-path.sh
install -m755 "$seed/guest-reexec-socket.sh" /usr/lib/rynit/guest-reexec-socket.sh
install -m755 "$seed/guest-reexec-automount.sh" /usr/lib/rynit/guest-reexec-automount.sh
install -m755 "$seed/guest-reexec-mount.sh" /usr/lib/rynit/guest-reexec-mount.sh
install -m755 "$seed/guest-reexec-active-automount.sh" /usr/lib/rynit/guest-reexec-active-automount.sh
install -m755 "$seed/guest-reexec-automount-refusal.sh" /usr/lib/rynit/guest-reexec-automount-refusal.sh
install -m755 "$seed/guest-interactive-account.sh" /usr/lib/rynit/guest-interactive-account
install -m755 "$seed/guest-dinit-desktop-init.sh" /usr/lib/rynit/guest-dinit-desktop-init
install -m755 "$seed/guest-isolation-setup.sh" /usr/lib/rynit/guest-isolation-setup
install -m755 "$seed/guest-isolation-test.sh" /usr/lib/rynit/guest-isolation-test
install -m755 "$seed/guest-desktop-session.sh" /usr/lib/rynit/guest-desktop-session
for unit in "$seed/lab/"*; do
    [[ -f "$unit" ]] || continue
    if [[ ${unit##*/} == artix-lab.target || ${unit##*/} == artix-driver.service ]]; then
        [[ -f /usr/lib/rynit/system/artix-foundation.target ]] || continue
    fi
    if [[ ${unit##*/} == interactive-lab.target || ${unit##*/} == reexec-desktop-lab.target ]]; then
        [[ -f /usr/lib/rynit/system/artix-session.target ]] || continue
    fi
    if [[ ${unit##*/} == display-manager-*.target || ${unit##*/} == display-manager-*.service ]]; then
        [[ -f /usr/lib/rynit/system/artix-session.target ]] || continue
    fi
    install -m644 "$unit" /etc/rynit/system/
done
rynalyze verify
if [[ -f $seed/compile-compare-graph ]]; then
    mount --bind /usr/lib/rynit/compare/rynit /etc/rynit/system
    mount --bind /usr/lib/rynit/compare/empty /usr/lib/rynit/system
    rynalyze compile
    umount /usr/lib/rynit/system /etc/rynit/system
    stat -c 'RYNIT_COMPARE_GRAPH_BYTES %s' /etc/rynit/graph.cache
fi
uuid=$(blkid -s UUID -o value /dev/vda1)
cat > /boot/grub/grub.cfg.next <<CONF
serial --unit=0 --speed=115200
terminal_input serial
terminal_output serial
set default=rynit
set timeout=3
menuentry 'Artix Linux (Rynit)' --id rynit {
    search --no-floppy --fs-uuid --set=root $uuid
    linux /boot/vmlinuz-linux root=UUID=$uuid rw console=ttyS0,115200n8 panic=1 init=/usr/bin/rynit
    initrd /boot/initramfs-linux.img
}
menuentry 'Artix Linux (Dinit recovery)' --id dinit {
    search --no-floppy --fs-uuid --set=root $uuid
    linux /boot/vmlinuz-linux root=UUID=$uuid rw console=ttyS0,115200n8 panic=1
    initrd /boot/initramfs-linux.img
}
CONF
mv /boot/grub/grub.cfg.next /boot/grub/grub.cfg
umount "$seed"
if [[ -e /run/dhcpcd/pid ]]; then dhcpcd -x || true; fi
sync
if ! mount -o remount,ro /; then
    if (( ! built )); then
        fuser -vm / || true
        echo RYNIT_DEPLOY_FAILED root-remount
        exit 1
    fi
    echo RYNIT_DEPLOY_ROOT_SYNCED_RW
fi
echo RYNIT_DEPLOY_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
