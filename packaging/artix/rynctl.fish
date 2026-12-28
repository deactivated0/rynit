function __rynctl_scope
    if contains -- --user (commandline -opc)
        echo --user
    else
        echo --system
    end
end

function __rynctl_units
    rynctl (__rynctl_scope) list-unit-files 2>/dev/null | string match -r '^[^[:space:]]+' | string match -v UNIT
end

function __rynctl_targets
    __rynctl_units | string match -r '^.*\.target$'
end

complete -c rynctl -f -n '__fish_use_subcommand' -a 'status start stop restart reload reload-or-restart enable disable mask unmask isolate rescue emergency is-active is-enabled is-failed is-system-running list-units list-unit-files list-dependencies list-timers list-sockets show cat edit daemon-reload daemon-reexec reset-failed get-default set-default reboot poweroff halt suspend hibernate exit'
complete -c rynctl -l user -d 'Manage user services'
complete -c rynctl -l system -d 'Manage system services'
complete -c rynctl -l all -d 'Include inactive units'
complete -c rynctl -l failed -d 'Show failed units'
complete -c rynctl -l type -x -a 'service target timer path socket mount automount swap crypt'
complete -c rynctl -l state -x -a 'active inactive failed activating deactivating'
complete -c rynctl -l no-pager -d 'Do not invoke a pager'
complete -c rynctl -l no-block -d 'Return before the job completes'
complete -c rynctl -l quiet -d 'Suppress normal output'
complete -c rynctl -l now -d 'Start or stop while enabling or disabling'
complete -c rynctl -l full -d 'Do not truncate output'
complete -c rynctl -l json -d 'Emit machine-readable output'
complete -c rynctl -l redact -d 'Hide inline Environment values in cat output'

complete -c rynctl -f -n '__fish_seen_subcommand_from status start stop restart reload reload-or-restart enable disable mask unmask isolate is-active is-enabled is-failed show cat edit list-dependencies reset-failed' -a '(__rynctl_units)'
complete -c rynctl -f -n '__fish_seen_subcommand_from set-default' -a '(__rynctl_targets)'
