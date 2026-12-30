#!/usr/bin/env bash
set -Eeuo pipefail
umask 077

usage() {
    cat <<'USAGE'
Usage: scripts/fuzz-smoke.sh [--sanitizer address|none] [--runs COUNT] [TARGET ...]

The default run fuzzes the four checked-in corpora: unit, ipc_request,
log_stream, and reexec_handoff. Build output, temporary files, working
corpora, and crash artifacts are kept in a private state directory on the
same filesystem as the repository. Override it with RYNIT_FUZZ_STATE.
USAGE
}

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
state=${RYNIT_FUZZ_STATE:-"$root/vm/state/fuzz-smoke"}
sanitizer=address
runs=100000
targets=()

while (($#)); do
    case $1 in
        --sanitizer)
            (($# >= 2)) || { usage >&2; exit 2; }
            sanitizer=$2
            shift 2
            ;;
        --runs)
            (($# >= 2)) || { usage >&2; exit 2; }
            runs=$2
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        --*)
            usage >&2
            exit 2
            ;;
        *)
            targets+=("$1")
            shift
            ;;
    esac
done

[[ $sanitizer == address || $sanitizer == none ]] || {
    echo 'sanitizer must be address or none' >&2
    exit 2
}
[[ $runs =~ ^[1-9][0-9]*$ ]] || {
    echo 'runs must be a positive decimal integer' >&2
    exit 2
}
if ((${#targets[@]} == 0)); then
    targets=(unit ipc_request log_stream reexec_handoff)
fi

check_device() {
    local path=$1 parent
    probe=$path
    while [[ ! -e $probe ]]; do
        parent=$(dirname -- "$probe")
        [[ $parent != "$probe" ]] || return 1
        probe=$parent
    done
    [[ $(stat -c %d "$probe") == "$repo_device" ]]
}

repo_device=$(stat -c %d "$root")
probe=$state
while [[ ! -e $probe ]]; do
    parent=$(dirname -- "$probe")
    [[ $parent != "$probe" ]] || {
        echo "cannot locate an existing parent for fuzz state: $state" >&2
        exit 1
    }
    probe=$parent
done
state_device=$(stat -c %d "$probe")
[[ $repo_device == "$state_device" ]] || {
    echo "fuzz state must stay on the repository's Games2 filesystem: $state" >&2
    exit 1
}
[[ ! -L $state ]] || {
    echo "fuzz state directory must not be a symlink: $state" >&2
    exit 1
}
mkdir -p -- "$state"
[[ -d $state && ! -L $state ]] || {
    echo "fuzz state is not a real directory: $state" >&2
    exit 1
}
state_dirs=(corpora artifacts tmp cargo-home target)
for directory in "${state_dirs[@]}"; do
    [[ ! -L $state/$directory ]] || {
        echo "fuzz state child must not be a symlink: $state/$directory" >&2
        exit 1
    }
done
mkdir -p -- "$state/corpora" "$state/artifacts" "$state/tmp" "$state/cargo-home" "$state/target"
for directory in '' "${state_dirs[@]}"; do
    path=$state
    [[ -z $directory ]] || path=$state/$directory
    check_device "$path" || {
        echo "fuzz state child left the repository's Games2 filesystem: $path" >&2
        exit 1
    }
done
chmod 700 "$state" "$state/corpora" "$state/artifacts" "$state/tmp" \
    "$state/cargo-home" "$state/target"
export CARGO_HOME=${CARGO_HOME:-"$state/cargo-home"}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-"$state/target"}
export TMPDIR=${TMPDIR:-"$state/tmp"}
export RUSTUP_TOOLCHAIN=${RUSTUP_TOOLCHAIN:-nightly}

for path in "$CARGO_HOME" "$CARGO_TARGET_DIR" "$TMPDIR"; do
    [[ $path == /* ]] || {
        echo "fuzz cache paths must be absolute: $path" >&2
        exit 1
    }
    check_device "$path" || {
        echo "fuzz cache path must stay on the repository's Games2 filesystem: $path" >&2
        exit 1
    }
done
mkdir -p -- "$CARGO_HOME" "$CARGO_TARGET_DIR" "$TMPDIR"

command -v cargo >/dev/null
cargo fuzz --version >/dev/null

for target in "${targets[@]}"; do
    case $target in
        unit) max_len=16384 ;;
        ipc_request) max_len=2048 ;;
        log_stream) max_len=8192 ;;
        reexec_manifest) max_len=16384 ;;
        reexec_lifecycle|reexec_scheduler|reexec_handoff) max_len=65536 ;;
        *)
            echo "unknown Rynit fuzz target: $target" >&2
            exit 2
            ;;
    esac
    seed="$root/fuzz/corpus/$target"
    run_dir=$(mktemp -d "$state/corpora/$target.XXXXXXXX")
    if [[ -d $seed ]]; then
        cp -a -- "$seed/." "$run_dir/"
    fi
    artifact_dir="$state/artifacts/$target"
    [[ ! -L $artifact_dir ]] || {
        echo "fuzz artifact directory must not be a symlink: $artifact_dir" >&2
        exit 1
    }
    mkdir -p -- "$artifact_dir"
    check_device "$artifact_dir" || {
        echo "fuzz artifacts left the repository's Games2 filesystem: $artifact_dir" >&2
        exit 1
    }
    chmod 700 "$artifact_dir"
    printf 'FUZZ_START target=%s runs=%s max_len=%s sanitizer=%s\n' \
        "$target" "$runs" "$max_len" "$sanitizer"
    cargo fuzz run --sanitizer "$sanitizer" "$target" "$run_dir" -- \
        "-runs=$runs" "-max_len=$max_len" "-artifact_prefix=$artifact_dir"
    printf 'FUZZ_PASS target=%s runs=%s max_len=%s sanitizer=%s\n' \
        "$target" "$runs" "$max_len" "$sanitizer"
done
