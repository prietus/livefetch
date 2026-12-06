use std::io::Write;
use std::time::Duration;

use anyhow::Result;

use crate::logo::Logo;

use super::Renderer;

/// Frames of one sweep, and how long each one stays up.
const SWEEP_FRAMES: usize = 24;
const FRAME_DELAY: Duration = Duration::from_millis(35);
/// Half-width of the highlight band, in columns.
const BAND: f32 = 7.0;
/// How far the band leans: columns of offset per row.
const SLANT: f32 = 0.6;

/// Draws the ASCII logo and animates a "shine": a slanted band of light that
/// sweeps across it from left to right, brightening the logo's own colours.
///
/// Frame 0 is the plain logo, so a snapshot (or the end of a loop) always
/// shows it exactly as it is stored.
pub struct AsciiLogoRenderer {
    /// One row of cells per logo line.
    rows: Vec<Vec<Cell>>,
    /// Largest slanted coordinate of any cell; the band travels this far.
    span: f32,
    animate: bool,
    /// Rest between sweeps when looping forever.
    pause: Option<Duration>,
    truecolor: bool,
}

#[derive(Clone, Copy)]
struct Cell {
    ch: char,
    /// SGR foreground code (31..=37) in bold, or 0 for the default colour.
    color: u8,
}

impl AsciiLogoRenderer {
    pub fn new(logo: &Logo, animate: bool, pause: Option<Duration>) -> Self {
        let rows: Vec<Vec<Cell>> = logo.lines.iter().map(|l| parse_line(l)).collect();
        let span = rows
            .iter()
            .enumerate()
            .map(|(y, row)| row.len() as f32 + y as f32 * SLANT)
            .fold(0.0, f32::max);
        let truecolor = std::env::var("COLORTERM")
            .map(|v| v == "truecolor" || v == "24bit")
            .unwrap_or(false);
        AsciiLogoRenderer { rows, span, animate, pause, truecolor }
    }

    /// Centre of the band for a frame, or `None` for a plain (resting) frame.
    fn band_centre(&self, frame_idx: usize) -> Option<f32> {
        if frame_idx == 0 || frame_idx > SWEEP_FRAMES {
            return None;
        }
        let t = (frame_idx - 1) as f32 / (SWEEP_FRAMES - 1) as f32;
        Some(-BAND + t * (self.span + 2.0 * BAND))
    }
}

impl Renderer for AsciiLogoRenderer {
    fn render_frame(&mut self, out: &mut dyn Write, frame_idx: usize) -> Result<Duration> {
        let centre = self.band_centre(frame_idx);
        let mut buf = String::from("\x1b[?2026h");
        for (y, row) in self.rows.iter().enumerate() {
            buf.push_str("\x1b8");
            if y > 0 {
                buf.push_str(&format!("\x1b[{y}B"));
            }
            let mut current = String::new();
            for (x, cell) in row.iter().enumerate() {
                if cell.ch == ' ' {
                    buf.push(' ');
                    continue;
                }
                let glow = centre.map_or(0.0, |c| {
                    (1.0 - ((x as f32 + y as f32 * SLANT) - c).abs() / BAND).max(0.0)
                });
                let style = self.style(cell.color, glow);
                if style != current {
                    buf.push_str(&style);
                    current = style;
                }
                buf.push(cell.ch);
            }
            buf.push_str("\x1b[0m");
        }
        buf.push_str("\x1b8\x1b[?2026l");
        out.write_all(buf.as_bytes())?;

        let resting_between_sweeps = frame_idx > SWEEP_FRAMES;
        Ok(match self.pause {
            Some(p) if resting_between_sweeps => p,
            _ => FRAME_DELAY,
        })
    }

    fn frame_count(&self) -> usize {
        if !self.animate {
            1
        } else if self.pause.is_some() {
            // Plain frame, the sweep, then a plain frame held for the pause.
            SWEEP_FRAMES + 2
        } else {
            SWEEP_FRAMES + 1
        }
    }
}

impl AsciiLogoRenderer {
    /// SGR sequence for a cell of base colour `color` lit by `glow` (0..=1).
    fn style(&self, color: u8, glow: f32) -> String {
        let base = if color == 0 {
            "\x1b[0m".to_string()
        } else {
            format!("\x1b[0;1;{color}m")
        };
        // Below this the cell keeps the terminal's own palette colour, so the
        // logo outside the band looks exactly as it always does.
        if glow < 0.15 {
            return base;
        }
        if !self.truecolor {
            return if glow > 0.5 { "\x1b[0;1;97m".to_string() } else { base };
        }
        let (r, g, b) = approx_rgb(color);
        let lift = |c: u8| (c as f32 + (255.0 - c as f32) * glow * 0.9).round() as u8;
        format!("\x1b[0;1;38;2;{};{};{}m", lift(r), lift(g), lift(b))
    }
}

/// Typical on-screen colour of the bold ANSI colours, to blend towards white.
fn approx_rgb(color: u8) -> (u8, u8, u8) {
    match color {
        31 => (240, 80, 90),
        32 => (90, 215, 110),
        33 => (240, 200, 80),
        34 => (90, 140, 250),
        35 => (210, 110, 240),
        36 => (60, 200, 230),
        37 => (235, 235, 235),
        _ => (200, 200, 200),
    }
}

/// Split a logo line into cells. The only escapes the bundled logos use are
/// `ESC[0m` and `ESC[1;3Xm`; anything else is dropped.
fn parse_line(line: &str) -> Vec<Cell> {
    let mut cells = Vec::new();
    let mut color = 0u8;
    let mut chars = line.chars();
    while let Some(ch) = chars.next() {
        if ch != '\x1b' {
            cells.push(Cell { ch, color });
            continue;
        }
        let seq: String = chars.by_ref().take_while(|c| !c.is_ascii_alphabetic()).collect();
        color = seq
            .trim_start_matches('[')
            .split(';')
            .filter_map(|p| p.parse::<u8>().ok())
            .find(|n| (31..=37).contains(n))
            .unwrap_or(0);
    }
    // Trailing blanks would only erase what sits to the right of the logo.
    while cells.last().is_some_and(|c| c.ch == ' ') {
        cells.pop();
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip(bytes: &[u8]) -> String {
        // Drop ESC 7/8 and CSI sequences, keeping the printable text.
        let s = String::from_utf8_lossy(bytes);
        let mut out = String::new();
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            if c != '\x1b' {
                out.push(c);
            } else if chars.peek() == Some(&'[') {
                for d in chars.by_ref() {
                    if d.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                chars.next();
            }
        }
        out
    }

    #[test]
    fn parses_colours() {
        let cells = parse_line("\x1b[1;36mab\x1b[1;31mc \x1b[0m  ");
        let got: Vec<(char, u8)> = cells.iter().map(|c| (c.ch, c.color)).collect();
        assert_eq!(got, [('a', 36), ('b', 36), ('c', 31)]);
    }

    #[test]
    fn every_frame_keeps_the_text_of_every_logo() {
        for logo in crate::logo::ALL {
            let mut r = AsciiLogoRenderer::new(logo, true, None);
            let plain: String = logo.lines.iter().map(|l| strip(l.as_bytes())).collect();
            let plain: String = plain.split_whitespace().collect();
            for i in 0..r.frame_count() {
                let mut out = Vec::new();
                r.render_frame(&mut out, i).unwrap();
                let text: String = strip(&out).split_whitespace().collect();
                assert_eq!(text, plain, "{} frame {i}", logo.name);
            }
        }
    }

    #[test]
    fn only_sweep_frames_differ_from_the_plain_logo() {
        let mut r = AsciiLogoRenderer::new(crate::logo::ALL[0], true, Some(Duration::from_secs(1)));
        r.truecolor = true;
        let mut frame = |i| {
            let mut out = Vec::new();
            let delay = r.render_frame(&mut out, i).unwrap();
            (out, delay)
        };
        let (rest, _) = frame(0);
        assert_ne!(frame(SWEEP_FRAMES / 2).0, rest);
        let (last, delay) = frame(SWEEP_FRAMES + 1);
        assert_eq!(last, rest);
        assert_eq!(delay, Duration::from_secs(1));
    }
}
