#!/usr/bin/bash
set -Eeuo pipefail

root=/run/rynit-reexec-path
rm -rf -- "$root"
install -d -m755 "$root/jobs" "$root/empty"
printf 'before\n' >"$root/modified"
