#!/usr/bin/env bash
# A scripted tour of livefetch, made to be screen-recorded: it "types" each
# command at a fake prompt, runs it, pauses, and clears the screen.
#
#   docs/demo.sh            # run the tour (about 50 seconds)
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

# Type a command at the prompt, then run it with the real binary.
run() {
    local shown="livefetch $*" i
    shown=${shown//$HOME/\~}
    printf '%s' "$prompt"
    sleep 0.4
    for ((i = 0; i < ${#shown}; i++)); do
        printf '%s' "${shown:i:1}"
        sleep 0.035
    done
    sleep 0.35
    printf '\n'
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

# 6. Back to the default, left on screen as the closing shot.
run --reveal cascade
sleep 1.5
