#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
mkdir -p benchmarks/runs
output=$(mktemp -d "benchmarks/runs/build-$(date -u +%Y%m%dT%H%M%SZ)-XXXXXXXX")
rustc -vV > "$output/toolchain.txt"
readelf --version | head -n1 >> "$output/toolchain.txt"
printf 'profile,opt_level,lto,codegen_units,panic,stripped_bytes,build_seconds\n' > "$output/build.csv"
for record in 'baseline 3 off 16 unwind' 'thin 3 thin 16 unwind' 'fat 3 fat 1 unwind' \
              'size z fat 1 unwind' 'abort 3 off 16 abort' 'size-abort z fat 1 abort'; do
    read -r name level lto units panic <<< "$record"
    directory="target/profiles/${output##*/}/$name"
    start=$SECONDS
    CARGO_PROFILE_RELEASE_OPT_LEVEL=$level CARGO_PROFILE_RELEASE_LTO=$lto \
        CARGO_PROFILE_RELEASE_CODEGEN_UNITS=$units CARGO_PROFILE_RELEASE_PANIC=$panic \
        cargo build --locked --release --bin rynit --target-dir "$directory" "$@"
    elapsed=$((SECONDS - start))
    strip --strip-all -o "$output/rynit-$name" "$directory/release/rynit"
    bytes=$(stat -c %s "$output/rynit-$name")
    printf '%s,%s,%s,%s,%s,%s,%s\n' "$name" "$level" "$lto" "$units" "$panic" "$bytes" "$elapsed" >> "$output/build.csv"
done
printf '%s\n' "$output"
