use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::Result;

use crate::config::Config;
use crate::image::{accent, Accent, ImageAsset};
use crate::info::{self, InfoLine, LineKind};
use crate::logo::Logo;
use crate::terminal::{self, renderers, Protocol};

pub fn run(
    cfg: Config,
    image: Option<ImageAsset>,
    ascii_logo: Option<&'static Logo>,
    proto: Protocol,
    cell: terminal::CellSize,
) -> Result<()> {

    let accent = accent_sgr(cfg.accent, image.as_ref());
    let info_lines = format_info(&info::collect(&cfg), &accent);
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
        compute_image_rows(asset, image_cols, &cell, info_rows)
    } else if let Some(l) = ascii_logo {
        l.height()
    } else {
        0
    };
    let total_rows = info_rows.max(image_rows).max(1);

    let mut stdout = io::stdout().lock();

    // Reserve vertical space and save the top-left anchor (DECSC). Every
    // subsequent paint restores to it (DECRC) and moves relative.
    write!(stdout, "\x1b[?25l")?;
    for _ in 0..total_rows {
        writeln!(stdout)?;
    }
    write!(stdout, "\x1b[{}A", total_rows)?;
    write!(stdout, "\x1b7")?;
    stdout.flush()?;

    paint_info(&mut stdout, &info_lines, info_col, info_rows)?;
    if image.is_none() {
        if let Some(logo) = ascii_logo {
            paint_logo(&mut stdout, logo)?;
        }
    }
    stdout.flush()?;

    let mut renderer =
        image.map(|asset| renderers::build(proto, asset, (image_cols, image_rows), cell));

    install_signal_handlers();

    let mut next_frame_at: Option<Instant> = None;
    let mut frame_idx = 0usize;
    if let Some(r) = renderer.as_mut() {
        if image_cols > 0 {
            let delay = r.render_frame(&mut stdout, 0)?;
            stdout.flush()?;
            let play = cfg.live || cfg.loops.is_some() || cfg.duration.is_some();
            if play && cfg.animate && r.frame_count() > 1 && cfg.loops != Some(0) {
                next_frame_at = Some(Instant::now() + delay);
            }
        }
    }

    // Animate until Ctrl-C, or until `--loops` / `--duration` runs out. The
    // info column is painted once and never refreshed.
    // Sleep in slices of at most 50ms so the stop flag is checked often
    // (std::thread::sleep retries on EINTR, so signals don't cut it short).
    let started = Instant::now();
    let mut loops_done = 0u32;
    while let Some(deadline) = next_frame_at {
        if stop_requested() {
            break;
        }
        let Some(r) = renderer.as_mut() else { break };
        let now = Instant::now();
        let timed_out = cfg.duration.is_some_and(|d| now.duration_since(started) >= d);
        if now < deadline && !timed_out {
            std::thread::sleep((deadline - now).min(Duration::from_millis(50)));
            continue;
        }
        frame_idx = (frame_idx + 1) % r.frame_count().max(1);
        if frame_idx == 0 {
            loops_done += 1;
        }
        if timed_out || cfg.loops.is_some_and(|n| loops_done >= n) {
            // Come to rest on the first frame.
            r.render_frame(&mut stdout, 0)?;
            stdout.flush()?;
            break;
        }
        let delay = r.render_frame(&mut stdout, frame_idx)?;
        stdout.flush()?;
        next_frame_at = Some(Instant::now() + delay);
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

fn compute_image_rows(
    asset: &ImageAsset,
    cols: u16,
    cell: &terminal::CellSize,
    info_rows: u16,
) -> u16 {
    let f = &asset.frames[0];
    let aspect = f.width as f32 / f.height as f32;
    let (cw, ch) = cell.cell_px.unwrap_or((8, 16));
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

/// Paint a static ASCII logo once at the saved anchor. Each line writes at
/// column 0 of its row; the info column is positioned to the right of
/// `image_cols + gutter`, so the two never collide. Static, so no redraws.
fn paint_logo<W: Write>(out: &mut W, logo: &Logo) -> Result<()> {
    for (i, line) in logo.lines.iter().enumerate() {
        write!(out, "\x1b8")?;
        if i > 0 {
            write!(out, "\x1b[{}B", i)?;
        }
        out.write_all(line.as_bytes())?;
    }
    write!(out, "\x1b8")?;
    Ok(())
}

/// SGR sequence (bold + colour) for the title and labels.
fn accent_sgr(accent: Accent, image: Option<&ImageAsset>) -> String {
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
    let truecolor = std::env::var("COLORTERM")
        .map(|v| v == "truecolor" || v == "24bit")
        .unwrap_or(false);
    if truecolor {
        format!("\x1b[1;38;2;{r};{g};{b}m")
    } else {
        // Nearest entry of the 6x6x6 colour cube (indices 16..=231).
        let q = |v: u8| (v as u16 * 5 + 127) / 255;
        format!("\x1b[1;38;5;{}m", 16 + 36 * q(r) + 6 * q(g) + q(b))
    }
}

fn format_info(info: &[InfoLine], accent: &str) -> Vec<String> {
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
