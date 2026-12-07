use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::Result;

use crate::config::Config;
use crate::image::{accent, Accent, ImageAsset};
use crate::info::{self, InfoLine, LineKind};
use crate::logo::Logo;
use crate::terminal::{self, renderers, Protocol};

/// How the info column makes its entrance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Reveal {
    /// All at once.
    None,
    /// Line by line, top to bottom.
    Cascade,
    /// Typed out, each line a beat behind the one above.
    Type,
}

impl Reveal {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" => Ok(Reveal::None),
            "cascade" => Ok(Reveal::Cascade),
            "type" => Ok(Reveal::Type),
            _ => Err(anyhow::anyhow!("reveal expects none|cascade|type")),
        }
    }

    /// The part of `lines` visible `elapsed` after the start, and whether
    /// that is everything.
    fn visible(self, lines: &[String], elapsed: Duration) -> (Vec<String>, bool) {
        let ms = elapsed.as_millis() as usize;
        match self {
            Reveal::None => (lines.to_vec(), true),
            Reveal::Cascade => {
                const PER_LINE_MS: usize = 35;
                let shown = (ms / PER_LINE_MS + 1).min(lines.len());
                (lines[..shown].to_vec(), shown == lines.len())
            }
            Reveal::Type => {
                const LINE_STAGGER_MS: usize = 40;
                const MS_PER_CHAR: usize = 7;
                let mut done = true;
                let shown = lines
                    .iter()
                    .enumerate()
                    .map(|(i, line)| {
                        let chars = ms.saturating_sub(i * LINE_STAGGER_MS) / MS_PER_CHAR;
                        let (text, complete) = truncate_visible(line, chars);
                        done &= complete;
                        text
                    })
                    .collect();
                (shown, done)
            }
        }
    }
}

/// The first `max` printable characters of an SGR-styled line (escape
/// sequences are kept and don't count), and whether that is the whole line.
fn truncate_visible(line: &str, max: usize) -> (String, bool) {
    let mut out = String::new();
    let mut seen = 0;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            out.push(c);
            for d in chars.by_ref() {
                out.push(d);
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        } else if seen == max {
            out.push_str("\x1b[0m");
            return (out, false);
        } else {
            out.push(c);
            seen += 1;
        }
    }
    (out, true)
}

pub fn run(
    cfg: Config,
    image: Option<ImageAsset>,
    ascii_logo: Option<&'static Logo>,
    proto: Protocol,
    cell: terminal::CellSize,
) -> Result<()> {
    let accent = accent_sgr(cfg.accent, image.as_ref(), truecolor_env());
    let mut info_lines = format_info(&info::collect(&cfg), &accent);
    let info_rows = info_lines.len() as u16;

    let image_cols = if image.is_some() && proto != Protocol::None {
        cfg.image_cols.min(cell.cols.saturating_sub(20))
    } else if let Some(l) = ascii_logo {
        l.width.min(cell.cols.saturating_sub(20))
    } else {
        0
    };
    let gutter: u16 = if image_cols > 0 { 2 } else { 0 };
    let info_col = image_cols + gutter;

    let image_rows = if let Some(asset) = &image {
        compute_image_rows(asset, image_cols, cell.cell_px.unwrap_or((8, 16)), info_rows)
    } else if let Some(l) = ascii_logo {
        l.height()
    } else {
        0
    };
    let total_rows = info_rows.max(image_rows).max(1);

    let mut stdout = io::stdout().lock();
    let interactive = {
        use crossterm::tty::IsTty;
        stdout.is_tty()
    };
    if interactive {
        // A line longer than the window would wrap onto the row below and
        // run over the logo; cut it at the right edge instead.
        let room = cell.cols.saturating_sub(info_col) as usize;
        for line in &mut info_lines {
            *line = truncate_visible(line, room).0;
        }
    }

    // Reserve vertical space and save the top-left anchor (DECSC). Every
    // subsequent paint restores to it (DECRC) and moves relative.
    write!(stdout, "\x1b[?25l")?;
    for _ in 0..total_rows {
        writeln!(stdout)?;
    }
    write!(stdout, "\x1b[{}A", total_rows)?;
    write!(stdout, "\x1b7")?;
    stdout.flush()?;

    // The info column either appears at once or makes an entrance, which
    // only makes sense with someone watching.
    let mut reveal = (cfg.reveal != Reveal::None && cfg.animate && interactive)
        .then(|| (cfg.reveal, Instant::now()));
    if reveal.is_none() {
        paint_info(&mut stdout, &info_lines, info_col, info_rows)?;
        stdout.flush()?;
    }

    let mut renderer: Option<Box<dyn renderers::Renderer>> = match (image, ascii_logo) {
        (Some(asset), _) => Some(renderers::build(proto, asset, (image_cols, image_rows), cell)),
        (None, Some(logo)) => {
            // Looping forever: rest a moment between passes.
            let unbounded = cfg.loops.is_none() && cfg.duration.is_none();
            let pause = (cfg.live && unbounded).then(|| Duration::from_millis(1800));
            let effect = renderers::AsciiEffect::from_effect(cfg.effect).filter(|_| cfg.animate);
            Some(Box::new(renderers::AsciiLogoRenderer::new(logo, effect, pause)))
        }
        (None, None) => None,
    };
    if image_cols == 0 {
        renderer = None;
    }

    install_signal_handlers();

    let mut next_frame_at: Option<Instant> = None;
    let mut frame_idx = 0usize;
    if let Some(r) = renderer.as_mut() {
        let wants_play = cfg.live || cfg.loops.is_some() || cfg.duration.is_some();
        if wants_play && cfg.animate && r.frame_count() > 1 && cfg.loops != Some(0) {
            let delay = r.render_frame(&mut stdout, 0)?;
            next_frame_at = Some(Instant::now() + delay);
        } else {
            r.render_rest(&mut stdout)?;
        }
        stdout.flush()?;
    }

    // Play until Ctrl-C, a key press, or `--loops` / `--duration` running
    // out. Two clocks tick here: the logo's frames and the info's entrance.
    if next_frame_at.is_some() || reveal.is_some() {
        let input = terminal::input::QuietInput::enable();
        let unbounded = cfg.live && cfg.loops.is_none() && cfg.duration.is_none();
        let started = Instant::now();
        let mut loops_done = 0u32;
        let mut last_reveal: Option<Vec<String>> = None;
        // Leave the picture at rest (not mid-turn) unless we simply ran out
        // of frames to play.
        let mut interrupted = false;

        loop {
            if stop_requested() {
                interrupted = true;
                break;
            }
            let now = Instant::now();

            if let Some((kind, since)) = reveal {
                let (shown, complete) = kind.visible(&info_lines, now.duration_since(since));
                if last_reveal.as_ref() != Some(&shown) {
                    paint_info(&mut stdout, &shown, info_col, info_rows)?;
                    stdout.flush()?;
                    last_reveal = Some(shown);
                }
                if complete {
                    reveal = None;
                }
            }

            if let (Some(deadline), Some(r)) = (next_frame_at, renderer.as_mut()) {
                let timed_out = cfg.duration.is_some_and(|d| now.duration_since(started) >= d);
                if now >= deadline || timed_out {
                    frame_idx = (frame_idx + 1) % r.frame_count().max(1);
                    if frame_idx == 0 {
                        loops_done += 1;
                    }
                    if timed_out || cfg.loops.is_some_and(|n| loops_done >= n) {
                        r.render_rest(&mut stdout)?;
                        next_frame_at = None;
                    } else {
                        let delay = r.render_frame(&mut stdout, frame_idx)?;
                        next_frame_at = Some(Instant::now() + delay);
                    }
                    stdout.flush()?;
                }
            }

            if next_frame_at.is_none() && reveal.is_none() {
                break;
            }

            // Sleep until the next thing is due, in slices short enough to
            // keep the entrance smooth and the stop flag fresh. Any key ends
            // the show.
            let mut wait = Duration::from_millis(50);
            if let Some(deadline) = next_frame_at {
                wait = wait.min(deadline.saturating_duration_since(Instant::now()));
            }
            if reveal.is_some() {
                wait = wait.min(Duration::from_millis(12));
            }
            if input.key_pressed(wait) {
                interrupted = true;
                break;
            }
        }

        if interrupted {
            if let Some(r) = renderer.as_mut().filter(|_| next_frame_at.is_some()) {
                r.render_rest(&mut stdout)?;
            }
            if reveal.is_some() {
                paint_info(&mut stdout, &info_lines, info_col, info_rows)?;
            }
            stdout.flush()?;
        }
        // In a bounded run the key belongs to the shell: it was the user
        // starting to type. Under `--live` it only meant "quit".
        if unbounded {
            input.discard();
        }
    }

    if let Some(r) = renderer.as_mut() {
        r.finish(&mut stdout)?;
    }

    write!(stdout, "\x1b8")?;
    write!(stdout, "\x1b[{}B", total_rows)?;
    write!(stdout, "\r")?;
    write!(stdout, "\x1b[?25h")?;
    stdout.flush()?;
    Ok(())
}

/// Shared flag flipped by the signal handler. AtomicBool ops are async-signal
/// safe on every target we care about (lock-free relaxed store / load).
static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

fn stop_requested() -> bool {
    STOP_REQUESTED.load(Ordering::Relaxed)
}

fn install_signal_handlers() {
    #[cfg(unix)]
    unsafe {
        extern "C" fn handler(_sig: libc::c_int) {
            STOP_REQUESTED.store(true, Ordering::Relaxed);
        }
        let h = handler as *const () as libc::sighandler_t;
        libc::signal(libc::SIGINT, h);
        libc::signal(libc::SIGTERM, h);
    }
}

pub fn compute_image_rows(
    asset: &ImageAsset,
    cols: u16,
    (cw, ch): (u16, u16),
    info_rows: u16,
) -> u16 {
    let f = &asset.frames[0];
    let aspect = f.width as f32 / f.height as f32;
    let px_w = cols as f32 * cw as f32;
    let px_h = px_w / aspect;
    let rows = (px_h / ch as f32).round() as u16;
    rows.max(info_rows).max(1)
}

/// Paint `lines` starting at the saved anchor, indented `col` columns.
///
/// Always paints exactly `reserved` rows: shorter content is padded with blank
/// (erased) rows, longer content is truncated. `\x1b[K` erases from the cursor
/// to the end of the line, so stale text from a previous (longer) paint never
/// leaks into the current frame. The image sits to the left of `col`, so
/// erase-to-end-of-line never touches it.
fn paint_info<W: Write>(
    out: &mut W,
    lines: &[String],
    col: u16,
    reserved: u16,
) -> Result<()> {
    for i in 0..reserved {
        write!(out, "\x1b8")?;
        if i > 0 {
            write!(out, "\x1b[{}B", i)?;
        }
        if col > 0 {
            write!(out, "\x1b[{}C", col)?;
        }
        write!(out, "\x1b[K")?;
        if let Some(line) = lines.get(i as usize) {
            out.write_all(line.as_bytes())?;
        }
    }
    write!(out, "\x1b8")?;
    Ok(())
}

/// SGR sequence (bold + colour) for the title and labels.
pub fn accent_sgr(accent: Accent, image: Option<&ImageAsset>, truecolor: bool) -> String {
    let rgb = match accent {
        Accent::Default => None,
        Accent::Color(r, g, b) => Some((r, g, b)),
        Accent::Auto => image
            .and_then(|a| accent::dominant(&a.frames[0]))
            .map(accent::legible),
    };
    let Some((r, g, b)) = rgb else {
        return "\x1b[1;36m".to_string();
    };
    if truecolor {
        format!("\x1b[1;38;2;{r};{g};{b}m")
    } else {
        // Nearest entry of the 6x6x6 colour cube (indices 16..=231).
        let q = |v: u8| (v as u16 * 5 + 127) / 255;
        format!("\x1b[1;38;5;{}m", 16 + 36 * q(r) + 6 * q(g) + q(b))
    }
}

fn truecolor_env() -> bool {
    std::env::var("COLORTERM")
        .map(|v| v == "truecolor" || v == "24bit")
        .unwrap_or(false)
}

pub fn format_info(info: &[InfoLine], accent: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in info {
        match &line.kind {
            LineKind::Title(s) => out.push(format!("{accent}{s}\x1b[0m")),
            LineKind::Separator(n) => out.push(format!("\x1b[2m{}\x1b[0m", "─".repeat(*n))),
            LineKind::Field { label, value } => {
                out.push(format!("{accent}{label}\x1b[0m: {value}"));
            }
            LineKind::Break => out.push(String::new()),
            LineKind::Colors => {
                let mut s = String::new();
                for code in 0..8 {
                    s.push_str(&format!("\x1b[4{}m   \x1b[0m", code));
                }
                out.push(s);
                let mut s = String::new();
                for code in 0..8 {
                    s.push_str(&format!("\x1b[10{}m   \x1b[0m", code));
                }
                out.push(s);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines() -> Vec<String> {
        vec!["\x1b[1;36mOS\x1b[0m: Arch".to_string(), "\x1b[1;36mShell\x1b[0m: zsh".to_string()]
    }

    #[test]
    fn truncation_counts_printable_characters_only() {
        let line = &lines()[0];
        assert_eq!(truncate_visible(line, 0), ("\x1b[1;36m\x1b[0m".to_string(), false));
        assert_eq!(truncate_visible(line, 3), ("\x1b[1;36mOS\x1b[0m:\x1b[0m".to_string(), false));
        assert_eq!(truncate_visible(line, 8), (line.clone(), true));
        assert_eq!(truncate_visible(line, 99), (line.clone(), true));
    }

    #[test]
    fn cascade_adds_lines_until_all_are_there() {
        let all = lines();
        let (first, done) = Reveal::Cascade.visible(&all, Duration::ZERO);
        assert_eq!((first.len(), done), (1, false));
        let (later, done) = Reveal::Cascade.visible(&all, Duration::from_secs(1));
        assert_eq!((later, done), (all, true));
    }

    #[test]
    fn typing_grows_each_line_and_finishes() {
        let all = lines();
        let (early, done) = Reveal::Type.visible(&all, Duration::from_millis(20));
        assert!(!done && early[0].contains("OS") && !early[0].contains("Arch"));
        // The second line starts a beat later.
        assert!(!early[1].contains('S'));
        assert_eq!(Reveal::Type.visible(&all, Duration::from_secs(2)), (all, true));
    }
}
