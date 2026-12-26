#!/usr/bin/env bash
# Extract signed Artix packages into the lab. The host package DB is read-only.
set -euo pipefail
root=$(cd -- "$(dirname -- "$0")" && pwd -P)
state=$root/state
source_device=$(stat -c '%d' "$root")
resolve_path() {
    python3 - "$1" "$2" <<'PY'
from pathlib import Path
import sys
print(Path(sys.argv[2]).resolve(strict=sys.argv[1] == "existing"))
PY
}
require_games2_cache_dir() {
    local cache_dir=$1 resolved_cache
    if [[ -L $cache_dir ]]; then
        resolved_cache=$(resolve_path missing "$cache_dir")
        echo "VM cache directory must not be a symlink: $cache_dir -> $resolved_cache" >&2
        return 1
    fi
    if [[ ! -e $cache_dir ]]; then mkdir -m700 -- "$cache_dir"; fi
    if [[ ! -d $cache_dir ]]; then
        echo "VM cache path must be a directory: $cache_dir" >&2
        return 1
    fi
    resolved_cache=$(resolve_path existing "$cache_dir")
    if [[ $(stat -c '%d' "$resolved_cache") != "$source_device" ]]; then
        echo "VM cache must stay on the Games2 filesystem: $resolved_cache" >&2
        return 1
    fi
}
state_path=$(resolve_path missing "$state")
probe=$state_path
while [[ ! -e $probe ]]; do probe=$(dirname -- "$probe"); done
[[ $(stat -c '%d' "$probe") == "$source_device" ]] || {
    echo "VM cache must stay on the Games2 filesystem: $state_path" >&2
    exit 1
}
mkdir -p "$state"
[[ $(stat -c '%d' "$state") == "$source_device" ]] || {
    echo "VM cache must stay on the Games2 filesystem: $state" >&2
    exit 1
}
export TMPDIR=$state/tmp XDG_CACHE_HOME=$state/cache
require_games2_cache_dir "$TMPDIR"
require_games2_cache_dir "$XDG_CACHE_HOME"
[[ ! -e $state/vendor ]] || { echo "Local QEMU destination already exists at $state/vendor"; exit 1; }
work=$(mktemp -d "$state/qemu-verify.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
mkdir -m700 "$work/keyring" "$work/vendor"
for keyring in /usr/share/pacman/keyrings/{artix,archlinux}.gpg; do
    [[ -r $keyring ]] || continue
    GNUPGHOME=$work/keyring gpg --batch --import "$keyring"
done
GNUPGHOME=$work/keyring gpg --batch --export > "$work/trusted.gpg"
test -s "$work/trusted.gpg"
# Bundle the QEMU shared-library dependencies as well as the executables. The
# host may already have these packages installed, so relying on pacman's
# dependency closure alone can leave the Games2-local tool cache incomplete.
pacman -Sp --print-format '%l' \
    world/qemu-system-x86 world/qemu-img \
    system/libaio system/libbpf system/elfutils system/libelf \
    world/liburing world/numactl world/capstone world/dtc > "$work/packages"
while IFS= read -r url; do
    [[ $url == https://* ]] || { echo "Expected an HTTPS Artix package URL"; exit 1; }
    file=$work/${url##*/}
    curl -fLSs --retry 3 -o "$file" "$url"
    curl -fLSs --retry 3 -o "$file.sig" "$url.sig"
    gpgv --keyring "$work/trusted.gpg" "$file.sig" "$file"
    bsdtar -xf "$file" -C "$work/vendor" usr
done < "$work/packages"
export LD_LIBRARY_PATH=$work/vendor/usr/lib
"$work/vendor/usr/bin/qemu-system-x86_64" --version
"$work/vendor/usr/bin/qemu-img" --version
mv "$work/vendor" "$state/vendor"
