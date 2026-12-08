use std::env;

use crate::config::{Config, ProtocolPref};

use super::CellSize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    Kitty,
    Iterm2,
    Sixel,
    Ansi,
    None,
}

pub fn detect_protocol(cfg: &Config, term: &CellSize) -> Protocol {
    match cfg.protocol {
        ProtocolPref::Kitty => Protocol::Kitty,
        ProtocolPref::Iterm2 => Protocol::Iterm2,
        ProtocolPref::Sixel => Protocol::Sixel,
        ProtocolPref::Ansi => Protocol::Ansi,
        ProtocolPref::None => Protocol::None,
        ProtocolPref::Auto => auto_detect(term),
    }
}

/// Running inside a tmux pane.
pub fn in_tmux() -> bool {
    env::var_os("TMUX").is_some_and(|v| !v.is_empty())
}

/// Whether tmux lets escape sequences through to the terminal around it
/// (`set -g allow-passthrough on`), which Kitty graphics need.
fn tmux_passthrough() -> bool {
    std::process::Command::new("tmux")
        .args(["show-options", "-Apv", "allow-passthrough"])
        .stderr(std::process::Stdio::null())
        .output()
        .map(|o| matches!(String::from_utf8_lossy(&o.stdout).trim(), "on" | "all"))
        .unwrap_or(false)
}

fn auto_detect(term: &CellSize) -> Protocol {
    let tmux = in_tmux();
    // Inside tmux these variables describe the terminal tmux was started
    // from, and `TERM` / `TERM_PROGRAM` describe tmux itself.
    let kitty = env::var_os("KITTY_WINDOW_ID").is_some()
        || env::var("TERM").map(|t| t == "xterm-kitty").unwrap_or(false);
    let ghostty_around_tmux = tmux && env::var_os("GHOSTTY_RESOURCES_DIR").is_some();
    if tmux && (kitty || ghostty_around_tmux) {
        if tmux_passthrough() {
            return Protocol::Kitty;
        }
        // No way through to the terminal: whatever tmux itself can draw.
        return if term.sixel { Protocol::Sixel } else { Protocol::Ansi };
    }
    if kitty {
        return Protocol::Kitty;
    }
    let term_program = env::var("TERM_PROGRAM").unwrap_or_default();
    if term_program == "iTerm.app" || term_program == "WezTerm" {
        return Protocol::Iterm2;
    }
    if env::var("LC_TERMINAL").map(|t| t == "iTerm2").unwrap_or(false) {
        return Protocol::Iterm2;
    }
    // ghostty supports Kitty protocol too.
    if term_program == "ghostty" {
        return Protocol::Kitty;
    }
    // foot, xterm (vt340), mlterm, Windows Terminal… announce sixel in DA1.
    if term.sixel {
        return Protocol::Sixel;
    }
    Protocol::Ansi
}
