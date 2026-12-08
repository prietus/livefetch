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

/// Where the logo sits relative to the info.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum LogoPosition {
    Left,
    Right,
    Top,
}

impl LogoPosition {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "left" => Ok(LogoPosition::Left),
            "right" => Ok(LogoPosition::Right),
            "top" => Ok(LogoPosition::Top),
            _ => Err(anyhow::anyhow!("logo_position expects left|right|top")),
        }
    }
}

/// Look of the colour swatches drawn by the `colors` module.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Swatch {
    Blocks,
    Dots,
    Bars,
    None,
}

impl Swatch {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "blocks" => Ok(Swatch::Blocks),
            "dots" => Ok(Swatch::Dots),
            "bars" => Ok(Swatch::Bars),
            "none" => Ok(Swatch::None),
            _ => Err(anyhow::anyhow!("swatch expects blocks|dots|bars|none")),
        }
    }
}

/// Top-left cells of the logo and of the info, and the size of the whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub logo: (u16, u16),
    pub info: (u16, u16),
    pub cols: u16,
    pub rows: u16,
}

/// Arrange a logo of `logo` (cols, rows) cells and an info block of `info`
/// (cols, rows) cells. A logo of zero columns means there is none.
pub fn place(position: LogoPosition, gap: u16, logo: (u16, u16), info: (u16, u16)) -> Placement {
    if logo.0 == 0 {
        return Placement { logo: (0, 0), info: (0, 0), cols: info.0, rows: info.1.max(1) };
    }
    let side_by_side = (logo.0 + gap + info.0, logo.1.max(info.1).max(1));
    match position {
        LogoPosition::Left => Placement {
            logo: (0, 0),
            info: (logo.0 + gap, 0),
            cols: side_by_side.0,
            rows: side_by_side.1,
        },
        LogoPosition::Right => Placement {
            logo: (info.0 + gap, 0),
            info: (0, 0),
            cols: side_by_side.0,
            rows: side_by_side.1,
        },
        LogoPosition::Top => {
            let spacer = gap.min(1);
            Placement {
                logo: (0, 0),
                info: (0, logo.1 + spacer),
                cols: logo.0.max(info.0),
                rows: (logo.1 + spacer + info.1).max(1),
            }
        }
    }
}

/// Number of printable characters in an SGR-styled line.
pub fn visible_len(line: &str) -> usize {
    let mut width = 0;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for d in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            width += 1;
        }
    }
    width
}

/// Renderers paint from the saved cursor position (`ESC 8`). This writer
/// follows every restore with a move, so a renderer that knows nothing about
/// layout can be put anywhere.
struct Shifted<'a> {
    inner: &'a mut dyn Write,
    shift: Vec<u8>,
    /// The last chunk ended in an ESC that may be the start of `ESC 8`.
    pending_esc: bool,
}

fn shifted(inner: &mut dyn Write, (col, row): (u16, u16)) -> Shifted<'_> {
    let mut shift = Vec::new();
    if row > 0 {
        shift.extend_from_slice(format!("\x1b[{row}B").as_bytes());
    }
    if col > 0 {
        shift.extend_from_slice(format!("\x1b[{col}C").as_bytes());
    }
    Shifted { inner, shift, pending_esc: false }
}

impl Write for Shifted<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.shift.is_empty() {
            return self.inner.write(buf);
        }
        if buf.is_empty() {
            return Ok(0);
        }
        let mut start = 0;
        if self.pending_esc {
            self.pending_esc = false;
            self.inner.write_all(b"\x1b")?;
            if buf[0] == b'8' {
                self.inner.write_all(b"8")?;
                self.inner.write_all(&self.shift)?;
                start = 1;
            }
        }
        let mut i = start;
        while i < buf.len() {
            if buf[i] == 0x1b {
                match buf.get(i + 1) {
                    Some(b'8') => {
                        self.inner.write_all(&buf[start..i + 2])?;
                        self.inner.write_all(&self.shift)?;
                        i += 2;
                        start = i;
                        continue;
                    }
                    Some(_) => {}
                    None => {
                        self.inner.write_all(&buf[start..i])?;
                        self.pending_esc = true;
                        return Ok(buf.len());
                    }
                }
            }
            i += 1;
        }
        self.inner.write_all(&buf[start..])?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.pending_esc {
            self.pending_esc = false;
            self.inner.write_all(b"\x1b")?;
        }
        self.inner.flush()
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
    let mut info_lines = format_info(&info::collect(&cfg), &accent, &cfg);
    let info_rows = info_lines.len() as u16;

    let image_cols = if image.is_some() && proto != Protocol::None {
        cfg.image_cols.min(cell.cols.saturating_sub(20))
    } else if let Some(l) = ascii_logo {
        l.width.min(cell.cols.saturating_sub(20))
    } else {
        0
    };
    let side_by_side = cfg.logo_position != LogoPosition::Top;
    // Beside the logo the gap can only take what the window has to spare.
    let gap = if side_by_side {
        cfg.gap.min(cell.cols.saturating_sub(image_cols + 10))
    } else {
        cfg.gap
    };

    let image_rows = if let Some(asset) = &image {
        // Next to the info the picture area is at least as tall as the text.
        let beside = if side_by_side { info_rows } else { 0 };
        compute_image_rows(asset, image_cols, cell.cell_px.unwrap_or((8, 16)), beside)
    } else if let Some(l) = ascii_logo {
        l.height()
    } else {
        0
    };

    let mut stdout = io::stdout().lock();
    let interactive = {
        use crossterm::tty::IsTty;
        stdout.is_tty()
    };
    if interactive {
        // A line longer than the window would wrap onto the row below and
        // run over the logo; cut it at the right edge instead.
        let taken = if side_by_side && image_cols > 0 { image_cols + gap } else { 0 };
        let room = cell.cols.saturating_sub(taken) as usize;
        for line in &mut info_lines {
            *line = truncate_visible(line, room).0;
        }
    }
    let info_width = info_lines.iter().map(|l| visible_len(l)).max().unwrap_or(0) as u16;
    let placed = place(cfg.logo_position, gap, (image_cols, image_rows), (info_width, info_rows));
    let total_rows = placed.rows;
    let logo_at = placed.logo;
    // With the logo to the right, clearing to the end of the line would wipe
    // it: clear only the info's own columns.
    let info_area = InfoArea {
        origin: placed.info,
        rows: info_rows,
        width: (logo_at.0 > 0).then_some(info_width),
    };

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
        paint_info(&mut stdout, &info_lines, info_area)?;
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
            let delay = r.render_frame(&mut shifted(&mut stdout, logo_at), 0)?;
            next_frame_at = Some(Instant::now() + delay);
        } else {
            r.render_rest(&mut shifted(&mut stdout, logo_at))?;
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
                    paint_info(&mut stdout, &shown, info_area)?;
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
                        r.render_rest(&mut shifted(&mut stdout, logo_at))?;
                        next_frame_at = None;
                    } else {
                        let delay = r.render_frame(&mut shifted(&mut stdout, logo_at), frame_idx)?;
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
                r.render_rest(&mut shifted(&mut stdout, logo_at))?;
            }
            if reveal.is_some() {
                paint_info(&mut stdout, &info_lines, info_area)?;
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

/// Where the info goes, relative to the saved anchor.
#[derive(Clone, Copy)]
struct InfoArea {
    origin: (u16, u16),
    rows: u16,
    /// Columns to clear before each line; `None` clears to the end of the
    /// line, which is only safe when nothing sits to the right.
    width: Option<u16>,
}

/// Paint `lines` into `area`.
///
/// Always paints exactly `area.rows` rows: shorter content is padded with
/// blank (erased) rows, longer content is truncated. Each row is erased
/// before it is written, so stale text from a previous (longer) paint never
/// leaks into the current frame.
fn paint_info<W: Write>(out: &mut W, lines: &[String], area: InfoArea) -> Result<()> {
    let (col, row) = area.origin;
    for i in 0..area.rows {
        write!(out, "\x1b8")?;
        if row + i > 0 {
            write!(out, "\x1b[{}B", row + i)?;
        }
        if col > 0 {
            write!(out, "\x1b[{}C", col)?;
        }
        match area.width {
            Some(0) => {}
            Some(w) => write!(out, "\x1b[{w}X")?,
            None => write!(out, "\x1b[K")?,
        }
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

pub fn format_info(info: &[InfoLine], accent: &str, cfg: &Config) -> Vec<String> {
    let sep = &cfg.separator;
    // Aligned: every value starts where the longest label's value does.
    let label_width = info
        .iter()
        .filter_map(|l| match &l.kind {
            LineKind::Field { label, .. } if cfg.align => Some(label.chars().count()),
            _ => None,
        })
        .max()
        .unwrap_or(0);

    let mut out = Vec::new();
    for line in info {
        match &line.kind {
            LineKind::Title(s) => out.push(format!("{accent}{s}\x1b[0m")),
            LineKind::Separator(n) => out.push(format!("\x1b[2m{}\x1b[0m", "─".repeat(*n))),
            LineKind::Field { label, value } => {
                let pad = " ".repeat(label_width.saturating_sub(label.chars().count()));
                out.push(format!("{accent}{label}\x1b[0m{sep}{pad}{value}"));
            }
            LineKind::Break => out.push(String::new()),
            LineKind::Colors => {
                // Two rows: the eight normal colours, then the bright ones.
                let cell = |normal: bool, code: u8| match (cfg.swatch, normal) {
                    (Swatch::Blocks, true) => format!("\x1b[4{code}m   \x1b[0m"),
                    (Swatch::Blocks, false) => format!("\x1b[10{code}m   \x1b[0m"),
                    (Swatch::Dots, true) => format!("\x1b[3{code}m● \x1b[0m"),
                    (Swatch::Dots, false) => format!("\x1b[9{code}m● \x1b[0m"),
                    (Swatch::Bars, true) => format!("\x1b[3{code}m━━━\x1b[0m"),
                    (Swatch::Bars, false) => format!("\x1b[9{code}m━━━\x1b[0m"),
                    (Swatch::None, _) => String::new(),
                };
                if cfg.swatch != Swatch::None {
                    out.push((0..8).map(|c| cell(true, c)).collect());
                    out.push((0..8).map(|c| cell(false, c)).collect());
                }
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
    fn placements() {
        let (logo, info) = ((30, 12), (40, 18));
        let left = place(LogoPosition::Left, 2, logo, info);
        assert_eq!((left.logo, left.info, left.cols, left.rows), ((0, 0), (32, 0), 72, 18));
        let right = place(LogoPosition::Right, 3, logo, info);
        assert_eq!((right.logo, right.info, right.cols, right.rows), ((43, 0), (0, 0), 73, 18));
        let top = place(LogoPosition::Top, 2, logo, info);
        assert_eq!((top.logo, top.info, top.cols, top.rows), ((0, 0), (0, 13), 40, 31));
        assert_eq!(place(LogoPosition::Top, 0, logo, info).info, (0, 12));
        // No logo: the info starts at the anchor whatever was asked.
        let none = place(LogoPosition::Right, 2, (0, 0), info);
        assert_eq!((none.info, none.cols, none.rows), ((0, 0), 40, 18));
    }

    #[test]
    fn shifted_writer_moves_after_every_restore() {
        let mut sink: Vec<u8> = Vec::new();
        {
            let mut out = shifted(&mut sink, (5, 2));
            out.write_all(b"\x1b8ab\x1b[0m\x1b").unwrap();
            out.write_all(b"8c\x1b").unwrap();
            out.write_all(b"[1mz").unwrap();
            out.flush().unwrap();
        }
        assert_eq!(sink, b"\x1b8\x1b[2B\x1b[5Cab\x1b[0m\x1b8\x1b[2B\x1b[5Cc\x1b[1mz");

        let mut plain: Vec<u8> = Vec::new();
        shifted(&mut plain, (0, 0)).write_all(b"\x1b8x").unwrap();
        assert_eq!(plain, b"\x1b8x");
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
