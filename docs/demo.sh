#!/usr/bin/env bash
# A scripted tour of livefetch, made to be screen-recorded: it "types" each
# command at a fake prompt, runs it, pauses, and clears the screen.
#
#   docs/demo.sh            # run the tour (about 70 seconds)
#   LIVEFETCH=/path/to/livefetch docs/demo.sh
#
# Start your recorder, run this in a terminal of roughly 100x32, stop the
# recorder when the prompt comes back.

set -u

here=$(cd "$(dirname "$0")" && pwd)
if [ -z "${LIVEFETCH:-}" ]; then
    if [ -x "$here/../target/release/livefetch" ]; then
        LIVEFETCH="$here/../target/release/livefetch"
    else
        LIVEFETCH=livefetch
    fi
fi

prompt=$'\e[1;32m❯\e[0m '

# "Type" a line at the prompt.
type_line() {
    local shown=$1 i
    printf '%s' "$prompt"
    sleep 0.4
    for ((i = 0; i < ${#shown}; i++)); do
        printf '%s' "${shown:i:1}"
        sleep 0.035
    done
    sleep 0.35
    printf '\n'
}

# Type a livefetch command, then run it with the real binary.
run() {
    local shown=livefetch arg
    for arg in "$@"; do
        case $arg in
            *' '*) shown+=" \"$arg\"" ;;
            *) shown+=" $arg" ;;
        esac
    done
    type_line "${shown//$HOME/\~}"
    "$LIVEFETCH" "$@"
}

# Pause on the result, then start the next scene on a clean screen.
next() {
    sleep "${1:-1.2}"
    clear
}

clear

# 1. Out of the box: the logo of this system, one turn, prompt back.
run
next

# 2. The info makes an entrance while the logo does a full flip.
run --effect flip --reveal type
next

# 3. Other distros, other effects.
run --logo debian --effect glitch --detail minimal
next 0.8
run --logo fedora --effect rainbow --detail minimal
next 0.8
run --logo macos --effect shine --detail minimal
next 0.8

# 4. ASCII art is animated too.
run --logo-style ascii --effect matrix --detail minimal
next 0.8
run --logo-style ascii --logo ubuntu --effect rainbow --loops 2 --detail minimal
next 0.8

# 5. Any picture works; a solid background is removed on the fly.
if [ -f "$HOME/Pictures/arch_coin.gif" ]; then
    run --image ~/Pictures/arch_coin.gif --chroma auto --loops 2 --detail minimal
    next 0.8
fi

# 6. The layout is yours: logo on the right or on top, values in a column,
#    other separators and swatches.
run --logo-position right --align --swatch dots
next
run --logo-position top --separator " → " --detail minimal
next

# 7. Your own modules: any command can be a line of info.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat > "$work/custom.json" <<'JSON'
{
  "custom": [
    { "name": "today", "label": "Today",     "command": "date '+%A %d %B, %H:%M'" },
    { "name": "procs", "label": "Processes", "command": "ps -e | wc -l" }
  ]
}
JSON
cd "$work"
type_line "cat custom.json"
cat custom.json
sleep 1.6
printf '\n'
run --config custom.json --detail minimal
next 1.6

# 8. Back to the default, left on screen as the closing shot.
run --reveal cascade
sleep 1.5
