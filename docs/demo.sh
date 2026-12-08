#!/usr/bin/env bash
# A scripted tour of livefetch, made to be screen-recorded: it "types" each
# command at a fake prompt, runs it, pauses, and clears the screen.
#
#   docs/demo.sh            # run the tour (about 150 seconds)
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

# The same, for a command that runs until stopped: let it play for a
# while, then end it the way Ctrl-C would.
run_for() {
    local secs=$1 pid
    shift
    type_line "livefetch $*"
    # A background job gets no terminal on stdin unless it is given one.
    "$LIVEFETCH" "$@" < /dev/tty &
    pid=$!
    sleep "$secs"
    kill -INT "$pid" 2>/dev/null
    wait "$pid" 2>/dev/null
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
run --logo manjaro --effect flip --reveal type
next

# 3. Other distros, other effects.
run --logo debian --effect glitch --detail minimal
next 0.8
run --logo fedora --effect rainbow --detail minimal
next 0.8
run --logo macos --effect shine --detail minimal
next 0.8
run --logo ubuntu --effect bounce --detail minimal
next 0.8
run --logo nixos --effect wave --detail minimal
next 0.8

# 3b. The plate behind the logo can be other things than a coin, each with
#     a move of its own; or nothing at all, leaving just the mark.
run --logo opensuse --logo-shape hexagon --detail minimal
next 0.8
run --logo debian --logo-shape squircle --detail minimal
next 0.8
run --logo fedora --logo-shape ring --detail minimal
next 0.8
run --logo ubuntu --logo-shape shield --detail minimal
next 0.8
run --logo-shape none --effect wave --detail minimal
next 0.8

# 3c. Without a plate, each logo moves the way that suits it: swirls and
#     wheels turn, the penguin rocks on its feet, Slackware leans back.
run --logo debian --logo-shape none --detail minimal
next 0.8
run --logo nixos --logo-shape none --detail minimal
next 0.8
run --logo tux --logo-shape none --detail minimal
next 0.8
run --logo slackware --logo-shape none --detail minimal
next 0.8

# 4. ASCII art is animated too: rained in, typed out, glitched, snowed on.
run --logo-style ascii --effect matrix --detail minimal
next 0.8
run --logo slackware --logo-style ascii --effect type --detail minimal
next 0.8
run --logo debian --logo-style ascii --effect glitch --detail minimal
next 0.8
run --logo-style ascii --effect wave --particles snow --detail minimal
next 0.8

# 5. Any picture works; a solid background is removed on the fly.
if [ -f "$HOME/Pictures/arch_coin.gif" ]; then
    run --image ~/Pictures/arch_coin.gif --chroma auto --loops 2 --detail minimal
    next 0.8
fi

# 6. The layout is yours: logo on the right or on top, values in a column,
#    other separators and swatches.
run --logo mint --logo-position right --align --swatch dots
next
run --logo gentoo --logo-position top --separator " → " --detail minimal
next

# 7. Dress it up: a frame, a colour fade, icons (needs a Nerd Font), and
#    weather over the logo (here on Alpine's mountains as they rise).
run --logo endeavouros --border rounded --gradient --icons
next
run --logo alpine --logo-shape none --particles snow --detail minimal
next

# 8. Your own modules: any command can be a line of info.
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
run --logo pop --config custom.json --detail minimal
next 1.6

# 9. Live: the logo keeps moving and the info stays current.
run_for 5 --config custom.json --live --refresh 1 --modules title,clock,today,procs
next 0.6

# 10. Back to the default, left on screen as the closing shot.
run --reveal cascade
sleep 1.5
