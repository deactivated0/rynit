#!/usr/bin/env bash
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
bash -n "$root/packaging/artix/rynctl.bash"
test -s "$root/packaging/artix/_rynctl"
test -s "$root/packaging/artix/rynctl.fish"
grep -Fq 'usr/share/zsh/site-functions/_rynctl' "$root/packaging/artix/PKGBUILD"
grep -Fq 'usr/share/fish/vendor_completions.d/rynctl.fish' "$root/packaging/artix/PKGBUILD"

bash -s -- "$root/packaging/artix/rynctl.bash" <<'BASH'
set -euo pipefail
source "$1"
rynctl() {
  if [[ $1 == --user ]]; then
    printf 'UNIT FILE STATE\nuser-agent.service enabled\n'
  else
    printf 'UNIT FILE STATE\nnginx.service enabled\nnetwork.target enabled\n'
  fi
}
assert_has() {
  [[ " ${COMPREPLY[*]} " == *" $1 "* ]] || {
    printf 'expected completion %q in: %s\n' "$1" "${COMPREPLY[*]}" >&2
    exit 1
  }
}

COMP_WORDS=(rynctl start ngi)
COMP_CWORD=2
_rynctl
assert_has nginx.service

COMP_WORDS=(rynctl --user status --state failed user)
COMP_CWORD=5
_rynctl
assert_has user-agent.service

COMP_WORDS=(rynctl --type=serv)
COMP_CWORD=1
_rynctl
assert_has --type=service

COMP_WORDS=(rynctl daemon-r)
COMP_CWORD=1
_rynctl
assert_has daemon-reexec

COMP_WORDS=(rynctl --red)
COMP_CWORD=1
_rynctl
assert_has --redact
BASH

if command -v zsh >/dev/null 2>&1; then
  zsh -n "$root/packaging/artix/_rynctl"
fi

echo 'shell completion checks passed'
