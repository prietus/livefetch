# livefetch

A fastfetch-style system info tool, with two twists the others don't have:

1. **Animated logos** — GIF / WebP / PNG / JPG, rendered with Kitty graphics, iTerm2 inline images, sixel, or a half-block ANSI fallback. With no image given it shows a built-in logo of your distro (auto-detected from `/etc/os-release`): a coin that spins once on terminals with graphics, ASCII art elsewhere.
2. **Optional live mode** — pass `--live` and it stays open, animating the logo until Ctrl-C or a key press. Without it, the logo plays once and you get your prompt back; any key cuts the animation short and is passed on to the shell, so you can start typing right away.

![A tour of livefetch: built-in logos, effects, logo shapes, signature moves, animated ASCII, particles on ASCII, chroma keying, layouts, frames, icons, particles, custom modules and live refresh](docs/demo.webp)

The tour above is [`docs/demo.sh`](docs/demo.sh); run it to see the same thing in your own terminal.

![livefetch on Linux: the Arch coin spinning in foot](docs/demo-linux.webp)

![livefetch on macOS: the built-in apple logo in kitty](docs/demo-macos.webp)

## Install

### Arch Linux (AUR)

```sh
yay -S livefetch-bin    # prebuilt binary from the latest GitHub release (x86_64)
yay -S livefetch-git    # builds from master
```

(or `paru`, or any AUR helper of your choice)

### From source

```sh
cargo install --path .
```

Or build a release binary:

```sh
cargo build --release
# binary lands in target/release/livefetch
```

Requires a recent Rust toolchain (2021 edition).

## Usage

```sh
# Snapshot mode (default): print info + first frame and exit (good for .zshrc)
livefetch --image ~/Pictures/tux.gif

# Live mode: keeps animating the image until Ctrl-C
livefetch --image ~/Pictures/tux.gif --live

# Play the animation once (or for a fixed time), then hand the prompt back —
# the animated version of "print and exit", made for .zshrc
livefetch --image ~/Pictures/tux.gif --loops 1
livefetch --image ~/Pictures/tux.gif --duration 1.5

# Title and labels take the logo's dominant colour by default; override it
livefetch --image ~/Pictures/tux.gif --accent '#ff8800'   # or `none` for cyan

# Pick the image protocol explicitly
livefetch --protocol kitty   # or iterm2, sixel, ansi, none

# More or less system info
livefetch --detail minimal   # OS, kernel, uptime, shell, CPU, memory
livefetch --detail full      # every module (normal is the default)

# Custom module list
livefetch --modules os,kernel,cpu,memory,disk

# List every available module
livefetch --list-modules

# Force a specific distro logo (auto-detected by default; `none` disables it)
livefetch --logo arch
livefetch --list-logos

# No flags: the built-in logo of your distro. On Kitty / iTerm2 / sixel
# terminals it is a brand-coloured coin (a blue apple on macOS) that spins once and hands the prompt
# back; elsewhere it is the ASCII art.
livefetch
livefetch --logo debian --live          # another distro, spinning until Ctrl-C
livefetch --effect flip --loops 2       # a different animation: flip, pulse,
                                        # float, glitch, rainbow, shine
livefetch --effect none                 # still coin, exits immediately
livefetch --logo-style ascii            # always the ASCII art
# The ASCII art is animated too: a band of light sweeps across it once
# (again and again with --live). `--effect none` keeps it plain.
livefetch --logo-style ascii --effect rainbow --live
livefetch --logo-style ascii --effect matrix    # characters rain into place
livefetch --logo-style ascii --effect type      # written out character by character
livefetch --logo-style ascii --effect wave --live
livefetch --logo-style ascii --effect glitch
livefetch --logo-style ascii --particles snow   # particles work on ASCII too

# Your own logos: drop <name>.gif / .webp / .png / .jpg in
# ~/.config/livefetch/logos/ (e.g. arch.gif) and it replaces the built-in one
# for that distro.

# Let the system info make an entrance while the logo plays
livefetch --reveal type                 # or `cascade`

# Dress it up: a frame, a colour fade, Nerd Font icons, snow over the logo
livefetch --border rounded --gradient --icons
livefetch --logo-shape hexagon             # the plate behind the logo: circle, squircle,
livefetch --logo-shape none                #   hexagon, shield, ring, or none (just the mark)
livefetch --logo debian --effect signature # the move that suits each logo
livefetch --particles snow

# A small live dashboard: the clock and your own modules, updated every second
livefetch --live --refresh 1 --modules title,clock,song

# Rearrange it: logo on the right or on top, values in a column, round swatches
livefetch --logo-position right --align --swatch dots
livefetch --logo-position top --separator " → "

# Save the whole thing as a picture instead of printing it (no screen
# recorder needed): animated .webp / .gif, or a still .png
livefetch --export demo.webp

# Effects also bring any still picture to life: spin, pulse or float
livefetch --image ~/Pictures/avatar.png --effect float   # one loop, then exit
livefetch --image ~/Pictures/avatar.png --live           # spins until Ctrl-C

# Strip a solid background from the logo (handy for transparent-looking gifs).
# Only the background connected to the image borders is removed, so details of
# the same colour inside the logo survive.
livefetch --image logo.gif --chroma auto
# ...or remove that colour everywhere, holes included
livefetch --image logo.gif --chroma auto --chroma-fill all
livefetch --image logo.gif --chroma '#ffffff' --chroma-tolerance 32
```

### Flags

| Flag | Description |
| --- | --- |
| `--image <PATH>` | Image to display (gif / webp / png / jpg). |
| `--protocol <auto\|kitty\|iterm2\|sixel\|ansi\|none>` | Force a specific image protocol. |
| `--image-cols <N>` | Columns reserved for the image (default 34). |
| `--no-animate` | Render only the first frame. |
| `--live` | Stay open and keep animating the logo until Ctrl-C or a key press. |
| `--loops <N>` | Play the animation N times, then rest on the first frame and exit. |
| `--duration <SECS>` | Play the animation for this long (decimals allowed), then rest on the first frame and exit. With `--loops`, whichever ends first wins. |
| `--accent <auto\|none\|#RRGGBB>` | Colour of the title and labels. `auto` (default) uses the image's dominant colour; `none` keeps the classic cyan. |
| `-d`, `--detail <minimal\|normal\|full>` | How much system info to show (default `normal`). |
| `--modules <a,b,c>` | Override the module list (wins over `--detail`). |
| `--list-modules` | Print every available module + description. |
| `--logo <NAME>` | Built-in distro logo when no `--image` is given. `auto` (default), `none`, or any name from `--list-logos`. Distros with an image logo but no ASCII art of their own (Rocky, Alma, Garuda, FreeBSD…) get the penguin on terminals without graphics. |
| `--effect <NAME>` | Animation for a still picture: `spin`, `flip` (full turn showing the back), `pulse`, `float`, `glitch`, `rainbow`, `shine`, `wave` (ripples like a flag), `bounce` (a hop with a squash on landing), `rotate` (turns like a wheel), `swing` (rocks on its base), `rise` (sinks and rises again), `heartbeat`, `lean` (leans back and takes its time), `signature`, or `none`. `signature` picks the move that suits the built-in logo: Debian, NixOS, Ubuntu, Fedora and Void turn, Arch and Alpine rise, the penguin and the BSD mascots rock, Raspberry Pi beats, Slackware leans back, Kali glitches, and the rest wave; other pictures spin. Plays one loop unless `--loops`, `--duration` or `--live` say otherwise. The built-in image logo uses `spin` by default; a static `--image` stays still unless you give an effect or one of those three flags (which imply `spin`). Already-animated images are left as they are. The ASCII logo knows `shine` (its default), `rainbow`, `wave`, `glitch`, `matrix` and `type`; other names give it `shine`, and `none` turns it off. |
| `--reveal <none\|cascade\|type>` | Entrance of the system info: line by line, or typed out. Default `none`. |
| `--export <FILE>` | Save the output as an animated `.webp` / `.gif` (one loop of the logo) or a still `.png` instead of printing it. Uses a built-in font and colour scheme, so it looks the same everywhere. |
| `--logo-shape <circle\|squircle\|hexagon\|shield\|ring\|none>` | The plate behind the built-in image logo. `ring` keeps only the rim and `none` drops the plate, leaving the mark in the distro's colour. Each shape has its own default effect (`circle`, `hexagon` and `ring` spin, `squircle` flips, `shield` shines, `none` plays the logo's `signature`); `--effect` overrides it. Ignored for `--image`, your own logo files and the macOS logo. |
| `--particles <snow\|rain\|sparks>` | Particles drifting over the logo, on top of any effect. On the ASCII logo they are characters (`*`, `|`, `+`). Plays two loops (three on ASCII) unless told otherwise. |
| `--icons [on\|only]` | Nerd Font icons before the labels (`on`, also plain `--icons`) or instead of them (`only`). Needs a Nerd Font in your terminal. |
| `--gradient [#RRGGBB,#RRGGBB]` | Fade the label colour from the first line to the last. Plain `--gradient` starts at the accent colour. |
| `--border <rounded\|square>` | A frame around the info, with the title set into its top edge. |
| `--refresh <SECS>` | With `--live`: gather the info again every so often, so the `clock` module and your custom modules stay current. |
| `--no-cache` | Do not read or write the logo cache. |
| `--logo-position <left\|right\|top>` | Where the logo goes relative to the info. Default `left`. |
| `--gap <N>` | Empty columns between the logo and the info (default 2). With the logo on top, any gap above 0 leaves one blank row. |
| `--separator <TEXT>` | Text between a label and its value. Default `": "`. |
| `--align` | Line the values up in a column. |
| `--swatch <blocks\|dots\|bars\|none>` | Look of the `colors` module. Default `blocks`. |
| `--logo-style <auto\|image\|ascii>` | Built-in logo when no `--image` is given. `auto` (default): image logo on Kitty / iTerm2 / sixel, ASCII art elsewhere. |
| `--list-logos` | Print every logo name and whether it has an image logo, ASCII art or both. |
| `--chroma <auto\|#RRGGBB\|none>` | Remove a solid background colour from the image. |
| `--chroma-fill <edges\|all>` | `edges` (default) removes only the background connected to the image borders; `all` removes every matching pixel. |
| `--chroma-tolerance <0-255>` | Per-channel tolerance when matching the chroma colour. |
| `--config <PATH>` | Path to a JSON config (default `~/.config/livefetch/config.json`). |
| `--gen-config` | Write a starter config with every default spelled out (to `--config`, or the default path). Never overwrites an existing file. |
| `--completions <bash\|zsh\|fish\|elvish\|powershell>` | Print a completion script for that shell. |
| `--man` | Print the manual page in roff. |

### Shell completions and man page

The AUR packages install both. Anywhere else:

```sh
livefetch --completions zsh  > ~/.zfunc/_livefetch        # a directory in your $fpath
livefetch --completions bash > ~/.local/share/bash-completion/completions/livefetch
livefetch --completions fish > ~/.config/fish/completions/livefetch.fish
livefetch --man > ~/.local/share/man/man1/livefetch.1
```

### Config file

`~/.config/livefetch/config.json` (or `%APPDATA%\livefetch\config.json` on Windows).
`livefetch --gen-config` writes one to start from. Every key is optional:

```json
{
  "image": "~/Pictures/tux.gif",
  "protocol": "auto",
  "image_cols": 34,
  "animate": true,
  "live": false,
  "loops": 1,
  "accent": "auto",
  "detail": "normal",
  "modules": ["title", "separator", "os", "kernel", "cpu", "memory", "disk", "colors"],
  "chroma": "auto",
  "chroma_fill": "edges",
  "chroma_tolerance": 24,
  "logo": "auto",
  "effect": "spin",
  "reveal": "none",
  "logo_position": "left",
  "gap": 2,
  "separator": ": ",
  "align": false,
  "swatch": "blocks",
  "icons": "off",
  "gradient": "none",
  "border": "none",
  "particles": "snow",
  "refresh": 2,
  "custom": [
    { "name": "song", "label": "Playing", "command": "mpc current" }
  ],
  "logo_style": "auto"
}
```

CLI flags always override the config file.

## Modules

Run `livefetch --list-modules` for the full set. A quick summary:

- **Identity**: `title`, `separator`, `os`, `host`, `kernel`, `init`, `uptime`, `loadavg`, `packages`
- **Session**: `shell`, `terminal`, `session`, `de`, `wm`, `resolution`
- **Hardware**: `cpu`, `cputemp`, `memory`, `swap`, `disk`
- **Network**: `localip`, `localip6`
- **Misc**: `audio`, `theme`, `battery`, `locale`, `clock`, `gpu`, `gpudriver`
- **Layout**: `break`, `colors`

Every module is computed once at startup; `--live` only animates the logo.

### Custom modules

Anything a command can print can be a line of info. Describe it in the config
file under `custom`:

```json
{
  "custom": [
    { "name": "song",    "label": "Playing", "command": "mpc current" },
    { "name": "weather", "label": "Weather", "command": "curl -s 'wttr.in?format=%c+%t'", "timeout": 3 },
    { "name": "updates", "label": "Updates", "command": "checkupdates | wc -l" }
  ]
}
```

- `name` is what you call it in `modules` / `--modules`; `label` is what is shown (the name when left out).
- `command` runs with `sh -c` (`cmd /C` on Windows). Each line it prints becomes a line of info, up to eight; colours and control characters are stripped.
- A command that fails, prints nothing, or takes longer than `timeout` seconds (default 2) is simply left out. All of them start together, so three slow commands cost the time of the slowest.
- With a `--detail` preset, your modules are added at the end, above the colour swatches. With an explicit module list they go wherever you name them: `--modules title,os,song,colors`.
- A custom module with the name of a built-in one replaces it.
- `"icon": "…"` sets the glyph shown with `--icons`.

`--list-modules` shows yours below the built-in ones.

## Startup time and the logo cache

livefetch is meant to run every time a terminal opens, so the logo is only
prepared once: the frames encoded for your terminal (sixel data, or pixels
scaled for Kitty) are kept in `~/.cache/livefetch` and reused while the
picture, the options and the size of the window's cells stay the same. Up to
twelve logos are kept; `--no-cache` bypasses it and deleting the folder is
always safe. The system info is gathered on a second thread meanwhile.

## tmux

Inside tmux livefetch asks tmux which terminal is attached and draws for that one:

- **Sixel terminals** (foot, xterm…): sixel, through tmux's own sixel support (tmux 3.4+ built with it). tmux repaints the picture on every frame, so animations flicker a little; `--no-animate` or `--loops 1` keep it calm.
- **Kitty / Ghostty**: needs `set -g allow-passthrough on` in `tmux.conf`. The logo is then drawn with Kitty's Unicode placeholders, so it scrolls and moves with the pane like text.
- **Anything else**, or Kitty / Ghostty without the passthrough: the animated ASCII logo.

Animations are limited to 200 frames inside tmux.

## Platform support

| Platform | Status |
| --- | --- |
| Linux | First-class. All modules. |
| macOS | First-class. All modules except Linux-specific (`init`, `cputemp`, GTK `theme`). |
| Windows | Core modules work; some platform-specific bits return `n/a`. |

Terminal protocols:

- **Kitty** — Kitty, Ghostty (auto-detected).
- **iTerm2 inline images** — iTerm2, WezTerm.
- **Sixel** — foot, xterm (`-ti vt340`), mlterm, Windows Terminal… auto-detected from the terminal's device attributes.
- **ANSI half-blocks** — fallback for anything else (Alacritty, tmux, terminals without graphics).

## Why not fastfetch / neofetch?

- They don't animate logos.
- They can't keep an animated logo running.

`livefetch` works as a drop-in replacement (print and exit, drop into your `.zshrc`), but pass `--live` and the logo keeps animating next to your system info until you Ctrl-C.

## Releases

Tag-driven via GitHub Actions. Pushing a tag matching `v*` builds release
binaries for Linux x86_64 and macOS aarch64 (Apple Silicon), and attaches
them — plus SHA-256 checksums — to a GitHub Release.

```sh
git tag v0.3.3
git push origin v0.3.3
```

## License

[MIT](LICENSE). Bundled ASCII distro logos are adapted from
[neofetch](https://github.com/dylanaraps/neofetch) (also MIT) — full notice in
[THIRD-PARTY-LICENSES](THIRD-PARTY-LICENSES). The built-in image logos are
rasterised from [font-logos](https://github.com/lukas-w/font-logos) (Unlicense);
the bitmap font used by `--export` is rasterised from
[JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) (OFL 1.1).
Distro and OS logos are trademarks of their respective owners.
