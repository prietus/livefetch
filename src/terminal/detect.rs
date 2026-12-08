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

/// The terminal attached to this tmux session: its `TERM` name and the
/// features tmux worked out for it (a comma-separated list).
fn tmux_client() -> Option<(String, String)> {
    let out = std::process::Command::new("tmux")
        .args(["display-message", "-p", "#{client_termname}|#{client_termfeatures}"])
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (name, features) = text.trim().split_once('|')?;
    (!name.is_empty()).then(|| (name.to_string(), features.to_string()))
}

/// What can be drawn inside tmux, given the terminal around it. tmux itself
/// always claims sixel when built with it, whatever is attached, so its own
/// answers to our queries say nothing: the client's name and features do.
fn tmux_protocol(name: &str, features: &str, passthrough: impl FnOnce() -> bool) -> Protocol {
    let name = name.to_ascii_lowercase();
    let kitty_graphics = name.contains("kitty") || name.contains("ghostty");
    if kitty_graphics && passthrough() {
        return Protocol::Kitty;
    }
    if features.split(',').any(|f| f.trim() == "sixel") {
        return Protocol::Sixel;
    }
    Protocol::Ansi
}

fn auto_detect(term: &CellSize) -> Protocol {
    let tmux = in_tmux();
    if tmux {
        if let Some((name, features)) = tmux_client() {
            return tmux_protocol(&name, &features, tmux_passthrough);
        }
    }
    // Inside a tmux too old to say what is attached, these variables still
    // describe the terminal tmux was started from.
    let kitty = env::var_os("KITTY_WINDOW_ID").is_some()
        || env::var("TERM").map(|t| t == "xterm-kitty").unwrap_or(false);
    let ghostty_around_tmux = tmux && env::var_os("GHOSTTY_RESOURCES_DIR").is_some();
    if tmux && (kitty || ghostty_around_tmux) {
        if tmux_passthrough() {
            return Protocol::Kitty;
        }
        return Protocol::Ansi;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_tmux_the_attached_terminal_decides() {
        let features = "256,RGB,bpaste,clipboard,sync,title";
        // Kitty graphics need the passthrough; without it, half-blocks.
        assert_eq!(tmux_protocol("xterm-ghostty", features, || true), Protocol::Kitty);
        assert_eq!(tmux_protocol("xterm-ghostty", features, || false), Protocol::Ansi);
        assert_eq!(tmux_protocol("xterm-kitty", features, || true), Protocol::Kitty);
        // Sixel only when the client has it, not because tmux was built with it.
        assert_eq!(tmux_protocol("foot", "256,RGB,sixel,sync", || false), Protocol::Sixel);
        assert_eq!(tmux_protocol("xterm-256color", features, || true), Protocol::Ansi);
    }
}
