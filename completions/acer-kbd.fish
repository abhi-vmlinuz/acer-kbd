# fish completion for acer-kbd
# Install as /usr/share/fish/vendor_completions.d/acer-kbd.fish

complete -c acer-kbd -f

complete -c acer-kbd -n '__fish_use_subcommand' -a on -d 'restore the last brightness'
complete -c acer-kbd -n '__fish_use_subcommand' -a off -d 'turn the backlight off'
complete -c acer-kbd -n '__fish_use_subcommand' -a toggle -d 'switch between on and off'
complete -c acer-kbd -n '__fish_use_subcommand' -a up -d 'raise brightness by N steps'
complete -c acer-kbd -n '__fish_use_subcommand' -a down -d 'lower brightness by N steps'
complete -c acer-kbd -n '__fish_use_subcommand' -a set -d 'fix a colour or preset'
complete -c acer-kbd -n '__fish_use_subcommand' -a brightness -d 'set brightness directly'
complete -c acer-kbd -n '__fish_use_subcommand' -a mode -d 'choose the colour source'
complete -c acer-kbd -n '__fish_use_subcommand' -a theme -d 'pick a colour from the DMS palette'
complete -c acer-kbd -n '__fish_use_subcommand' -a pick -d 'pick an arbitrary colour'
complete -c acer-kbd -n '__fish_use_subcommand' -a watch -d 'follow the theme'
complete -c acer-kbd -n '__fish_use_subcommand' -a presets -d 'list the built-in swatches'
complete -c acer-kbd -n '__fish_use_subcommand' -a apply -d 'push the config to the hardware'
complete -c acer-kbd -n '__fish_use_subcommand' -a status -d 'show hardware and config'
complete -c acer-kbd -n '__fish_use_subcommand' -a doctor -d 'check device, config and theme'

complete -c acer-kbd -l help -d 'show usage'
complete -c acer-kbd -l version -d 'print the version'
complete -c acer-kbd -l apply-state -d 'internal: used by the udev and sleep hooks'

complete -c acer-kbd -n '__fish_seen_subcommand_from mode' -a 'static theme'
complete -c acer-kbd -n '__fish_seen_subcommand_from set' -a '(acer-kbd presets 2>/dev/null | string replace -r "\s.*" "")'
complete -c acer-kbd -n '__fish_seen_subcommand_from status' -l json -d 'machine-readable output'
complete -c acer-kbd -n '__fish_seen_subcommand_from up down' -a '1 2 3 4 5'

complete -c acer-kbd -n '__fish_seen_subcommand_from theme' -l list -d 'print the palette slots'
complete -c acer-kbd -n '__fish_seen_subcommand_from theme' -l set -r -d 'select a palette slot' -a '(seq 0 15)'
complete -c acer-kbd -n '__fish_seen_subcommand_from theme' -l saturation -r -d 'minimum theme saturation, 0-100' -a '(seq 0 10 100)'
complete -c acer-kbd -n '__fish_seen_subcommand_from watch' -l interval -r -d 'retry period while the palette directory is missing'
