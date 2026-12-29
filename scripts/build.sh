#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
repo=$(pwd -P)
repo_device=$(stat -c '%d' -- "$repo")
variant=${1:-portable}
if (($# > 0)); then shift; fi
resolve_path() {
    python3 -c 'from pathlib import Path; import sys; print(Path(sys.argv[1]).resolve(strict=False))' "$1"
}
same_device_path() {
    local path=$1 purpose=$2 resolved probe
    if [[ $path != /* ]]; then path="$repo/$path"; fi
    resolved=$(resolve_path "$path") || {
        printf 'cannot resolve %s path: %s\n' "$purpose" "$path" >&2
        return 1
    }
    probe=$resolved
    while [[ ! -e $probe ]]; do
        [[ $probe == / ]] && break
        probe=$(dirname -- "$probe")
    done
    if [[ ! -e $probe ]] || [[ $(stat -c '%d' -- "$probe") != "$repo_device" ]]; then
        printf '%s must stay on the workspace filesystem: %s\n' "$purpose" "$resolved" >&2
        return 1
    fi
    printf '%s\n' "$resolved"
}

state=$(same_device_path "${RYNIT_LAB_STATE:-$repo/vm/state}" 'VM state')
TMPDIR=$(same_device_path "${TMPDIR:-$state/tmp}" 'VM temporary directory')
XDG_CACHE_HOME=$(same_device_path "${XDG_CACHE_HOME:-$state/cache}" 'VM cache')
CARGO_HOME=$(same_device_path "${CARGO_HOME:-$state/cargo-home}" 'Cargo cache')
CARGO_TARGET_DIR=$(same_device_path "${CARGO_TARGET_DIR:-$repo/target/$variant}" 'Cargo build directory')
export TMPDIR XDG_CACHE_HOME CARGO_HOME CARGO_TARGET_DIR
if [[ -n ${RYNIT_PGO_RAW_DIR:-} ]]; then
    RYNIT_PGO_RAW_DIR=$(same_device_path "$RYNIT_PGO_RAW_DIR" 'PGO output directory')
    export RYNIT_PGO_RAW_DIR
fi
if [[ -n ${RYNIT_PGO_DATA:-} ]]; then
    RYNIT_PGO_DATA=$(same_device_path "$RYNIT_PGO_DATA" 'PGO data file')
    export RYNIT_PGO_DATA
fi

cargo_args=("$@")
for ((index = 0; index < ${#cargo_args[@]}; index++)); do
    case ${cargo_args[index]} in
        --target-dir)
            if ((index + 1 >= ${#cargo_args[@]})); then
                echo '--target-dir requires a path' >&2
                exit 2
            fi
            same_device_path "${cargo_args[index + 1]}" 'Cargo --target-dir override' >/dev/null
            index=$((index + 1))
            ;;
        --target-dir=*)
            same_device_path "${cargo_args[index]#*=}" 'Cargo --target-dir override' >/dev/null
            ;;
    esac
done

mkdir -p -- "$TMPDIR" "$XDG_CACHE_HOME" "$CARGO_HOME"
case "$variant" in
    check-storage)
        printf 'VM state: %s\nTemporary files: %s\nXDG cache: %s\nCargo cache: %s\nCargo build: %s\n' \
            "$state" "$TMPDIR" "$XDG_CACHE_HOME" "$CARGO_HOME" "$CARGO_TARGET_DIR"
        ;;
    portable) cargo build --locked --release --bins "${cargo_args[@]}" ;;
    compact) CARGO_PROFILE_RELEASE_OPT_LEVEL=z \
                 cargo build --locked --release --bins "${cargo_args[@]}" ;;
    rynctl-compact) CARGO_PROFILE_RELEASE_OPT_LEVEL=z \
                       cargo build --locked --release -p rynit --bin rynctl "${cargo_args[@]}" ;;
    size) CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_PROFILE_RELEASE_PANIC=unwind \
              cargo build --locked --release --bins "${cargo_args[@]}" ;;
    static) RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-C target-feature=+crt-static" \
               cargo build --locked --release --bins "${cargo_args[@]}" ;;
    zen2) RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-C target-cpu=znver2" \
              cargo build --locked --release --bins "${cargo_args[@]}" ;;
    pgo-generate)
        : "${RYNIT_PGO_RAW_DIR:?set RYNIT_PGO_RAW_DIR to a writable profile-output directory}"
        mkdir -p -- "$RYNIT_PGO_RAW_DIR"
        RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-C profile-generate=$RYNIT_PGO_RAW_DIR" \
            cargo build --locked --release -p rynit --bin rynit --features pgo-dump "${cargo_args[@]}"
        ;;
    pgo-use)
        : "${RYNIT_PGO_DATA:?set RYNIT_PGO_DATA to a merged llvm-profdata file}"
        RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-C profile-use=$RYNIT_PGO_DATA" \
            cargo build --locked --release -p rynit --bin rynit "${cargo_args[@]}"
        ;;
    *) echo 'Usage: scripts/build.sh check-storage|portable|compact|rynctl-compact|size|static|zen2|pgo-generate|pgo-use [CARGO_OPTIONS...]' >&2; exit 2 ;;
esac
