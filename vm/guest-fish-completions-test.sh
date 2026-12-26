#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_FISH_COMPLETIONS_TEST_FAILED test-line=$LINENO' ERR

[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
fish --version
completion=/usr/share/fish/vendor_completions.d/rynctl.fish
test -r "$completion"
fish --no-config --no-execute "$completion"

complete_line() {
    fish --no-config --command 'source "$argv[1]"; complete -C "$argv[2]"' "$completion" "$1"
}

service_candidates=$(complete_line 'rynctl start rynctl-completion-probe.s')
grep -Fq 'rynctl-completion-probe.service' <<< "$service_candidates"
target_candidates=$(complete_line 'rynctl set-default rynctl-completion-probe.t')
grep -Fq 'rynctl-completion-probe.target' <<< "$target_candidates"
type_candidates=$(complete_line 'rynctl --type=serv')
grep -Eq '(^|=|[[:space:]])service([[:space:]]|$)' <<< "$type_candidates"
state_candidates=$(complete_line 'rynctl --state fa')
grep -Fq 'failed' <<< "$state_candidates"
command_candidates=$(complete_line 'rynctl daemon-r')
grep -Fq 'daemon-reexec' <<< "$command_candidates"

echo RYNIT_FISH_COMPLETIONS_RUNTIME_OK
echo RYNIT_FISH_COMPLETIONS_TEST_COMPLETE
rynctl poweroff
