#!/usr/bin/env bash
set -Eeuo pipefail
[[ $EUID == 0 && $(cat /sys/class/dmi/id/product_name) == RynitLab ]]
seed=${1:?expected mounted seed}
mkdir -p /dev/pts /dev/shm
mountpoint -q /dev/pts || mount -t devpts devpts /dev/pts
ip link set lo up
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
dhcpcd -4 -w -t 20 "$nic"
build=
test_tmp=
cleanup() {
    if [[ -n ${build:-} ]]; then
        rm -rf -- "$build"
    fi
    if [[ -n ${test_tmp:-} ]]; then
        rm -rf -- "$test_tmp"
    fi
    dhcpcd -4 -x "$nic" || true
    gpgconf --homedir /etc/pacman.d/gnupg --kill all || true
}
trap cleanup EXIT
install -d /etc/pacman.d
# Keep a second endpoint available because large package transfers can stall
# even when the mirror's repository databases and other packages respond.
printf '%s\n' \
    'Server = https://pkgpool.artixlinux.org/repos/$repo/os/$arch' \
    'Server = https://artix.wheaton.edu/repos/$repo/os/$arch' \
    >/etc/pacman.d/mirrorlist
pacman -Syu --needed --noconfirm base-devel rust
repair_rust_llvm_abi() {
    local probe config=/run/rynit-pacman.conf
    if probe=$(rustc -vV 2>&1); then
        printf '%s\n' "$probe"
        pacman -Q rust llvm-libs
        return
    fi
    if [[ $probe != *'version LLVM_23.1'* ]]; then
        printf '%s\n' "$probe" >&2
        return 1
    fi

    # Rust 1.100.1-2 expects the std::string LLVM_23.1 symbols exported by
    # Artix's matching llvm-libs 23.1.7-2 package. The stable 23.1.7-1
    # package can be present in the same guest and lacks those symbols.
    cp /etc/pacman.conf "$config"
    if ! grep -q '^\[world-gremlins\]$' "$config"; then
        cat >> "$config" <<'CONF'
[world-gremlins]
Server = https://artix.wheaton.edu/repos/world-gremlins/os/$arch
CONF
    fi
    echo 'RYNIT_BUILD_TOOLCHAIN repairing Rust/LLVM ABI with signed Artix llvm-libs'
    pacman --config "$config" -Sy --noconfirm world-gremlins/llvm-libs
    if ! probe=$(rustc -vV 2>&1); then
        printf '%s\n' "$probe" >&2
        return 1
    fi
    printf '%s\n' "$probe"
    pacman -Q rust llvm-libs
}
repair_rust_llvm_abi
printf 'int main(void) { return 0; }\n' | /usr/bin/cc -B/usr/bin -fuse-ld=bfd -x c -o /run/rynit-link-test -
getent passwd rynbuilder >/dev/null || useradd -m rynbuilder
test_tmp=$(mktemp -d /run/rynit-makepkg.XXXXXXXX)
chown rynbuilder:rynbuilder "$test_tmp"
build=$(mktemp -d /home/rynbuilder/build.XXXXXXXX)
cargo_target_dir="$build/cargo-target"
tar -xf "$seed/source.tar" -C "$build"
install -m644 "$seed/PKGBUILD" "$build/PKGBUILD"
if [[ -f "$seed/with-vm-reexec-test" ]]; then
    install -m644 "$seed/with-vm-reexec-test" "$build/with-vm-reexec-test"
fi
if [[ -f "$seed/with-epoll-diagnostics" ]]; then
    install -m644 "$seed/with-epoll-diagnostics" "$build/with-epoll-diagnostics"
fi
chown -R rynbuilder:rynbuilder "$build"
# Keep Cargo output outside makepkg's cleanable source tree and share it across
# the split packages. The target is inside the disposable build directory.
if [[ -f "$seed/manager-tests" ]]; then
    mapfile -t manager_tests <"$seed/manager-tests"
    ((${#manager_tests[@]} > 0)) || {
        echo 'manager test filter file is empty' >&2
        exit 2
    }
    cargo_test_args=()
    if [[ -f "$seed/with-vm-reexec-test" ]]; then
        cargo_test_args+=(--features vm-reexec-test)
    fi
    for manager_test in "${manager_tests[@]}"; do
        case "$manager_test" in
            exec_reload_reports_failure_and_enforces_the_service_deadline|\
            dependency_listing_includes_its_marker_within_the_byte_limit|\
            restart_budget_resets_after_a_stable_run) ;;
            *)
                echo "unsupported manager test filter: $manager_test" >&2
                exit 2
                ;;
        esac
        printf 'RYNIT_MANAGER_TEST_START test=%s\n' "$manager_test"
        runuser -u rynbuilder -- env TMPDIR="$test_tmp" \
            CARGO_TARGET_DIR="$cargo_target_dir" \
            CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=/usr/bin/cc \
            RUSTFLAGS='-C link-arg=-B/usr/bin -C link-arg=-fuse-ld=bfd' \
            bash -c 'cd "$1" && shift && exec cargo test --locked -p rynit "$@"' \
            _ "$build" "${cargo_test_args[@]}" --test manager "$manager_test" \
            -- --exact --test-threads=1
        printf 'RYNIT_MANAGER_TEST_PASS test=%s\n' "$manager_test"
    done
    runuser -u rynbuilder -- env TMPDIR="$test_tmp" \
        CARGO_TARGET_DIR="$cargo_target_dir" \
        CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=/usr/bin/cc \
        RUSTFLAGS='-C link-arg=-B/usr/bin -C link-arg=-fuse-ld=bfd' \
        bash -c 'cd "$1" && exec cargo build --locked --profile dev \
            --bin rynalyze --example lab-fixture --example schedule-work --example pam-session' \
        _ "$build"
    install -d -m755 /usr/lib/rynit
    install -m755 "$cargo_target_dir/debug/examples/lab-fixture" \
        "$cargo_target_dir/debug/examples/schedule-work" \
        "$cargo_target_dir/debug/examples/pam-session" /usr/lib/rynit/
    install -m755 "$cargo_target_dir/debug/rynalyze" /usr/bin/rynalyze
    exit 0
fi
runuser -u rynbuilder -- env TMPDIR="$test_tmp" CARGO_TARGET_DIR="$cargo_target_dir" \
    bash -c 'cd "$1" && makepkg --noconfirm --force --clean' _ "$build"
install -d -m700 /var/lib/rynit /var/lib/rynit/packages
base_packages=()
for package in "$build/"*.pkg.tar.zst; do
    install -m644 "$package" /var/lib/rynit/packages/
    base_packages+=("/var/lib/rynit/packages/${package##*/}")
done
# Development images may have unowned Rynit binaries left by an earlier
# binary-only deploy. Remove only those exact legacy paths, and only when
# pacman confirms that no installed package owns them. Keep package-owned
# files intact so real ownership conflicts still fail the transaction.
for path in /usr/bin/rynit /usr/bin/rynctl /usr/bin/rynlog /usr/bin/rynlogd /usr/bin/rynalyze; do
    if [[ -e "$path" || -L "$path" ]] && ! pacman -Qo "$path" >/dev/null 2>&1; then
        rm -- "$path"
    fi
done
# The dedicated /usr/lib/rynit namespace may also contain unowned files from
# an earlier deploy; allow only that namespace to be replaced by its packages.
pacman -U --noconfirm --overwrite '/usr/lib/rynit/*' "${base_packages[@]}"

# Build the lab executables in the guest with the same toolchain that builds
# the Rynit packages. The deployment host may not have a C linker driver, and
# these helpers must match the source being tested in this guest.
examples=(--example lab-fixture --example schedule-work --example pam-session)
if [[ -d "$seed/compare" ]]; then
    compare_boot=1
fi
fixture_rustflags='-C link-arg=-B/usr/bin -C link-arg=-fuse-ld=bfd'
# These are functional test fixtures, so release LTO only slows TCG builds.
# Keep compare-boot in release mode because it is used for boot measurements.
runuser -u rynbuilder -- env TMPDIR="$test_tmp" CC=/usr/bin/cc \
    CARGO_TARGET_DIR="$cargo_target_dir" \
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=/usr/bin/cc \
    RUSTFLAGS="$fixture_rustflags" cargo build --manifest-path "$build/Cargo.toml" \
        --locked --profile dev "${examples[@]}" \
        --target-dir "$cargo_target_dir"
install -m755 "$cargo_target_dir/debug/examples/lab-fixture" \
    "$cargo_target_dir/debug/examples/schedule-work" \
    "$cargo_target_dir/debug/examples/pam-session" /usr/lib/rynit/
if [[ ${compare_boot:-0} == 1 ]]; then
    rustflags='-C linker-features=-lld -C link-arg=-B/usr/bin -C link-arg=-fuse-ld=bfd'
    runuser -u rynbuilder -- env TMPDIR="$test_tmp" CC=/usr/bin/cc \
        CARGO_TARGET_DIR="$cargo_target_dir" \
        CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=/usr/bin/cc \
        RUSTFLAGS="$rustflags" cargo build --manifest-path "$build/Cargo.toml" \
            --locked --release --example compare-boot \
            --target-dir "$cargo_target_dir"
    install -m755 "$cargo_target_dir/release/examples/compare-boot" /usr/lib/rynit/
fi

if [[ -f "$seed/with-extras" ]]; then
    extras=()
    selection=$(<"$seed/with-extras")
    case "$selection" in
        ''|all) components=(compat migrate gaming artix) ;;
        compat|migrate|gaming|artix) components=("$selection") ;;
        *) echo "unknown optional package $selection" >&2; exit 1 ;;
    esac
    for component in "${components[@]}"; do
        case "$component" in
            artix)
                # The desktop integration PKGBUILD validates its session file.
                # Install this declared build dependency in the guest before
                # invoking makepkg as the unprivileged builder.
                pacman -S --needed --noconfirm desktop-file-utils
                ;;
        esac
        install -m644 "$build/packaging/artix/$component/PKGBUILD" "$build/PKGBUILD"
        chown rynbuilder:rynbuilder "$build/PKGBUILD"
        runuser -u rynbuilder -- env TMPDIR="$test_tmp" CARGO_TARGET_DIR="$cargo_target_dir" \
            bash -c 'cd "$1" && makepkg --noconfirm --force --clean' _ "$build"
        for package in "$build/rynit-$component-"*.pkg.tar.zst; do
            install -m644 "$package" /var/lib/rynit/packages/
            extras+=("/var/lib/rynit/packages/${package##*/}")
        done
    done
    pacman -U --noconfirm --overwrite '/usr/lib/rynit/*' "${extras[@]}"
fi

if [[ -f "$seed/compare-target-cpu" ]]; then
    target_cpu=$(<"$seed/compare-target-cpu")
    [[ $target_cpu == znver2 ]]
    candidate_target="$build/target-compare-$target_cpu"
    candidate="/run/rynit-compare-candidate/rynit"
    rustflags="-C linker-features=-lld -C link-arg=-B/usr/bin -C link-arg=-fuse-ld=bfd -C target-cpu=$target_cpu"
    runuser -u rynbuilder -- bash -c '
        cd -- "$1"
        export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=/usr/bin/cc
        export CARGO_TARGET_DIR="$3"
        export RUSTFLAGS="$2"
        cargo build --locked --release -p rynit --bin rynit --target-dir "$3"
    ' _ "$build" "$rustflags" "$candidate_target"
    install -d -m755 "${candidate%/*}"
    install -o root -g root -m755 "$candidate_target/release/rynit" "$candidate"
    strip --strip-all "$candidate"
    portable_sha=$(sha256sum /usr/bin/rynit | awk '{print $1}')
    candidate_sha=$(sha256sum "$candidate" | awk '{print $1}')
    rustc_version=$(rustc -V | tr ' ' '_')
    printf 'RYNIT_COMPARE_CANDIDATE_READY target_cpu=%s rustc=%s portable_sha256=%s candidate_sha256=%s\n' \
        "$target_cpu" "$rustc_version" "$portable_sha" "$candidate_sha"
fi

if [[ -f "$seed/compare-allocator" ]]; then
    allocator=$(<"$seed/compare-allocator")
    [[ $allocator == mimalloc-secure ]]
    candidate_target="$build/target-compare-allocator-$allocator"
    candidate="/run/rynit-compare-candidate/rynit"
    rustflags="-C linker-features=-lld -C link-arg=-B/usr/bin -C link-arg=-fuse-ld=bfd"
    runuser -u rynbuilder -- bash -c '
        cd -- "$1"
        export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=/usr/bin/cc
        export CARGO_TARGET_DIR="$3"
        export RUSTFLAGS="$2"
        # The Artix guest toolchain needs its compiler prefix made explicit
        # when a build script invokes cc (the direct package probe above uses
        # the same prefix). Keep this isolated to the optional C-backed
        # allocator candidate; the normal Rynit build remains Rust-only.
        export CC="/usr/bin/cc -B/usr/bin"
        cargo build --locked --release -p rynit --bin rynit \
            --features allocator-mimalloc --target-dir "$3"
    ' _ "$build" "$rustflags" "$candidate_target"
    install -d -m755 "${candidate%/*}"
    install -o root -g root -m755 "$candidate_target/release/rynit" "$candidate"
    strip --strip-all "$candidate"
    default_sha=$(sha256sum /usr/bin/rynit | awk '{print $1}')
    candidate_sha=$(sha256sum "$candidate" | awk '{print $1}')
    rustc_version=$(rustc -V | tr ' ' '_')
    c_compiler_version=$(cc -dumpfullversion -dumpversion | tr ' ' '_')
    printf 'RYNIT_COMPARE_ALLOCATOR_CANDIDATE_READY allocator=%s rustc=%s cc=%s default_sha256=%s candidate_sha256=%s\n' \
        "$allocator" "$rustc_version" "$c_compiler_version" "$default_sha" "$candidate_sha"
fi
