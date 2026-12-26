#!/usr/bin/env bash
set -Eeuo pipefail
caller=$PWD
cd "$(dirname "$0")"
root=$(pwd -P)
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
        printf 'VM cache directory must not be a symlink: %s -> %s\n' "$cache_dir" "$resolved_cache" >&2
        return 1
    fi
    if [[ ! -e $cache_dir ]]; then mkdir -m700 -- "$cache_dir"; fi
    if [[ ! -d $cache_dir ]]; then
        printf 'VM cache path must be a directory: %s\n' "$cache_dir" >&2
        return 1
    fi
    resolved_cache=$(resolve_path existing "$cache_dir")
    if [[ $(stat -c '%d' "$resolved_cache") != "$source_device" ]]; then
        printf 'VM cache must stay on the Games2 filesystem: %s\n' "$resolved_cache" >&2
        return 1
    fi
}
if [[ -n ${RYNIT_LAB_STATE:-} ]]; then
    state=$RYNIT_LAB_STATE
    [[ $state == /* ]] || state=$caller/$state
    cache=$state/arch-bootstrap
else
    cache=state/arch-bootstrap
fi
source_device=$(stat -c '%d' "$root")
cache_path=$(resolve_path missing "$cache")
probe=$cache_path
while [[ ! -e $probe ]]; do probe=$(dirname -- "$probe"); done
if [[ $(stat -c '%d' "$probe") != "$source_device" ]]; then
    printf 'VM cache must stay on the Games2 filesystem: %s\n' "$cache_path" >&2
    exit 1
fi
archive=$cache/rootfs.tar.zst
release=https://fastly.mirror.pkgbuild.com/iso/2026.12.01/archlinux-bootstrap-2026.12.01-x86_64.tar.zst
sha=9aae9261f3cbbbec396f73ca0173834f0f451e33679ad753f1a80a0dec7eeb0c
signer=3E80CA1A8B89F69CBA57D98A76A5EF9054449A5C
mkdir -p "$cache"
if [[ $(stat -c '%d' "$cache") != "$source_device" ]]; then
    printf 'VM cache must stay on the Games2 filesystem: %s\n' "$cache" >&2
    exit 1
fi
export TMPDIR=$cache/tmp XDG_CACHE_HOME=$cache/cache
require_games2_cache_dir "$TMPDIR"
require_games2_cache_dir "$XDG_CACHE_HOME"
keys=$(mktemp -d "$cache/keyring.XXXXXXXX")
trap 'gpgconf --homedir "$keys" --kill all || true; rm -rf -- "$keys" "$archive.part" "$archive.sig.part"' EXIT
if [[ ! -f $archive ]]; then
    curl --fail --location --silent --show-error --max-time 120 --retry 2 -o "$archive.part" "$release"
    curl --fail --location --silent --show-error --max-time 30 -o "$archive.sig.part" "$release.sig"
    candidate=$archive.part
    signature=$archive.sig.part
else
    candidate=$archive
    signature=$archive.sig
fi
printf '%s  %s\n' "$sha" "$candidate" | sha256sum -c
gpg --homedir "$keys" --batch --auto-key-locate clear,wkd --locate-external-key pierre@archlinux.org
status=$(gpg --homedir "$keys" --batch --status-fd 1 --verify "$signature" "$candidate")
grep -F "[GNUPG:] VALIDSIG $signer " <<<"$status"
if [[ $candidate != "$archive" ]]; then
    mv "$signature" "$archive.sig"
    mv "$candidate" "$archive"
fi
