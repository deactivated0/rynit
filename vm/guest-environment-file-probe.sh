#!/usr/bin/env bash
set -Eeuo pipefail
printf 'BASE=%s\nOVERRIDE=%s\nSPACED=%s\nLATE=%s\nOPTIONAL=%s\n' \
    "$BASE" "$OVERRIDE" "$SPACED" "$LATE" "${OPTIONAL-unset}" > /run/rynit-environment-file/observed
