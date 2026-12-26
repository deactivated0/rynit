#!/usr/bin/env bash
set -Eeuo pipefail
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(findmnt -n -o SOURCE /) == /dev/vda1 && $(blkid -s LABEL -o value /dev/vda1) == RYNIT_ARTIX ]]
pacman -Q rynit-artix elogind
install -d /dev/pts
mountpoint -q /dev/pts || mount -t devpts devpts /dev/pts
ip link set lo up
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
[[ -n $nic ]]
dhcpcd -4 -w -t 20 "$nic"
cleanup() {
    dhcpcd -4 -x "$nic" || true
    gpgconf --homedir /etc/pacman.d/gnupg --kill all || true
}
trap cleanup EXIT
packages=(labwc wayland-utils quickshell rtkit pipewire pipewire-audio pipewire-pulse wireplumber polkit polkit-gnome
          networkmanager seatd sddm xorg-server xf86-video-vesa)
pacman -Syu --needed --noconfirm "${packages[@]}"
pacman -Q "${packages[@]}"
