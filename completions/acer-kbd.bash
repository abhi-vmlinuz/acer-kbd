# bash completion for acer-kbd
# Install as /usr/share/bash-completion/completions/acer-kbd

_acer_kbd() {
    local cur prev
    cur=${COMP_WORDS[COMP_CWORD]}
    prev=${COMP_WORDS[COMP_CWORD-1]}

    local commands="on off toggle up down set brightness mode theme pick watch presets apply status doctor help version"

    if ((COMP_CWORD == 1)); then
        COMPREPLY=($(compgen -W "$commands --help --version --apply-state" -- "$cur"))
        return
    fi

    case ${COMP_WORDS[1]} in
        mode)
            COMPREPLY=($(compgen -W "static theme" -- "$cur"))
            ;;
        set)
            local presets
            presets=$(command acer-kbd presets 2>/dev/null | awk '{print $1}')
            COMPREPLY=($(compgen -W "$presets" -- "$cur"))
            ;;
        status)
            COMPREPLY=($(compgen -W "--json" -- "$cur"))
            ;;
        theme)
            if [[ $cur == -* ]]; then
                COMPREPLY=($(compgen -W "--list --set --saturation" -- "$cur"))
            elif [[ $prev == --set ]]; then
                COMPREPLY=($(compgen -W "0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15" -- "$cur"))
            fi
            ;;
        watch)
            COMPREPLY=($(compgen -W "--interval" -- "$cur"))
            ;;
        up | down)
            COMPREPLY=($(compgen -W "1 2 3 4 5" -- "$cur"))
            ;;
    esac
}

complete -F _acer_kbd acer-kbd
