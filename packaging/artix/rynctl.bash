_rynctl() {
  local scope=--system command= command_index=-1 unit_seen=0 word i
  local -a commands options units
  commands='status start stop restart reload reload-or-restart enable disable mask unmask isolate rescue emergency is-active is-enabled is-failed is-system-running list-units list-unit-files list-dependencies list-timers list-sockets show cat edit daemon-reload daemon-reexec reset-failed get-default set-default reboot poweroff halt suspend hibernate exit'
  options='--user --system --all --failed --type= --state= --no-pager --no-block --quiet --now --full --json --redact'
  for ((i = 1; i < COMP_CWORD; i++)); do
    word=${COMP_WORDS[i]}
    if (( i > 1 )) && [[ ${COMP_WORDS[i - 1]} == --type || ${COMP_WORDS[i - 1]} == --state ]]; then
      continue
    fi
    case $word in
      --user) scope=--user ;;
      --system) scope=--system ;;
    esac
    if [[ -z $command && $word != -* ]]; then
      command=$word
      command_index=$i
    elif [[ $command_index -ge 0 && $i -gt $command_index && $word != -* ]]; then
      unit_seen=1
    fi
  done

  if [[ ${COMP_WORDS[COMP_CWORD]} == --type=* ]]; then
    COMPREPLY=( $(compgen -W 'service target timer path socket mount automount swap crypt' -- "${COMP_WORDS[COMP_CWORD]#--type=}") )
    COMPREPLY=( "${COMPREPLY[@]/#/--type=}" )
    return
  fi
  if [[ ${COMP_WORDS[COMP_CWORD-1]} == --type ]]; then
    COMPREPLY=( $(compgen -W 'service target timer path socket mount automount swap crypt' -- "${COMP_WORDS[COMP_CWORD]}") )
    return
  fi
  if [[ ${COMP_WORDS[COMP_CWORD]} == --state=* ]]; then
    COMPREPLY=( $(compgen -W 'active inactive failed activating deactivating' -- "${COMP_WORDS[COMP_CWORD]#--state=}") )
    COMPREPLY=( "${COMPREPLY[@]/#/--state=}" )
    return
  fi
  if [[ ${COMP_WORDS[COMP_CWORD-1]} == --state ]]; then
    COMPREPLY=( $(compgen -W 'active inactive failed activating deactivating' -- "${COMP_WORDS[COMP_CWORD]}") )
    return
  fi

  case $command in
    status|start|stop|restart|reload|reload-or-restart|enable|disable|mask|unmask|isolate|is-active|is-enabled|is-failed|show|cat|edit|list-dependencies|reset-failed)
      if (( ! unit_seen )); then
        mapfile -t units < <(rynctl "$scope" list-unit-files 2>/dev/null | awk 'NR > 1 { print $1 }')
        COMPREPLY=( $(compgen -W "${units[*]}" -- "${COMP_WORDS[COMP_CWORD]}") )
      fi
      return
      ;;
    set-default)
      mapfile -t units < <(rynctl "$scope" list-unit-files 2>/dev/null | awk 'NR > 1 && $1 ~ /\.target$/ { print $1 }')
      COMPREPLY=( $(compgen -W "${units[*]}" -- "${COMP_WORDS[COMP_CWORD]}") )
      return
      ;;
  esac
  COMPREPLY=( $(compgen -W "$commands $options" -- "${COMP_WORDS[COMP_CWORD]}") )
}
complete -F _rynctl rynctl
