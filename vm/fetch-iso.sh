#!/usr/bin/env bash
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
[[ ! -e $state/artix.iso ]] || { echo "Verified-image destination already exists at $state/artix.iso"; exit 1; }
url=${1:-https://artix.unixpeople.org/iso/artix-base-dinit-20261102-x86_64.iso}
fingerprint=A574A1915CEDE31A3BFF5A68606520ACB886B428
work=$(mktemp -d "$state/iso-verify.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
curl -fLSs --retry 3 -o "$work/key.asc" "https://keyserver.ubuntu.com/pks/lookup?op=get&search=0x$fingerprint"
GNUPGHOME=$work gpg --batch --import "$work/key.asc"
GNUPGHOME=$work gpg --batch --export "$fingerprint" > "$work/artix.gpg"
test -s "$work/artix.gpg"
curl -fLS --retry 3 -o "$work/artix.iso" "$url"
curl -fLSs --retry 3 -o "$work/artix.iso.sig" "$url.sig"
gpgv --keyring "$work/artix.gpg" "$work/artix.iso.sig" "$work/artix.iso"
mv "$work/artix.iso" "$state/artix.iso"
sha256sum "$state/artix.iso"
