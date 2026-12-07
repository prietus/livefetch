use std::io::Write;
use std::time::Duration;

use anyhow::Result;

use crate::image::accent::hsl_to_rgb;
use crate::image::Effect;
use crate::logo::Logo;

use super::Renderer;

/// How far a band or gradient leans: columns of offset per row.
const SLANT: f32 = 0.6;
/// Half-width of the shine band, in columns.
const BAND: f32 = 7.0;
const MATRIX_GLYPHS: &[u8] = b"01<>/\\|=+*#$%&@";

/// The animations the ASCII logo knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AsciiEffect {
    /// A slanted band of light sweeps across, brightening the logo's colours.
    Shine,
    /// A colour-wheel gradient scrolls through the logo.
    Rainbow,
    /// Green characters rain down and settle into the logo.
    Matrix,
}

impl AsciiEffect {
    /// The ASCII counterpart of an `--effect`; image-only ones give the shine.
    pub fn from_effect(effect: Option<Effect>) -> Option<Self> {
        match effect {
            Some(Effect::None) => None,
            Some(Effect::Rainbow) => Some(AsciiEffect::Rainbow),
            Some(Effect::Matrix) => Some(AsciiEffect::Matrix),
            _ => Some(AsciiEffect::Shine),
        }
    }

    /// Frames of one pass and how long each stays up.
    fn timing(self) -> (usize, Duration) {
        match self {
            AsciiEffect::Shine => (24, Duration::from_millis(35)),
            AsciiEffect::Rainbow => (36, Duration::from_millis(45)),
            AsciiEffect::Matrix => (34, Duration::from_millis(45)),
        }
    }
}

/// Draws the ASCII logo, optionally animated.
///
/// The plain logo, exactly as stored, is the "rest" state: what a snapshot
/// shows and what every bounded animation ends on.
pub struct AsciiLogoRenderer {
    /// One row of cells per logo line.
    rows: Vec<Vec<Cell>>,
    /// Largest slanted coordinate of any cell.
    span: f32,
    effect: Option<AsciiEffect>,
    /// Rest between passes when looping forever.
    pause: Option<Duration>,
    truecolor: bool,
}

#[derive(Clone, Copy)]
struct Cell {
    ch: char,
    /// SGR foreground code (31..=37) in bold, or 0 for the default colour.
    color: u8,
}

/// What a cell looks like in a given frame.
enum Look {
    Plain,
    /// The cell's own colour lifted towards white by 0..=1.
    Glow(f32),
    Rgb(char, (u8, u8, u8)),
    /// Fallback for terminals without truecolor: a bold palette colour.
    Palette(char, u8),
    Blank,
}

impl AsciiLogoRenderer {
    pub fn new(logo: &Logo, effect: Option<AsciiEffect>, pause: Option<Duration>) -> Self {
        let rows: Vec<Vec<Cell>> = logo.lines.iter().map(|l| parse_line(l)).collect();
        let span = rows
            .iter()
            .enumerate()
            .map(|(y, row)| row.len() as f32 + y as f32 * SLANT)
            .fold(0.0, f32::max);
        let truecolor = std::env::var("COLORTERM")
            .map(|v| v == "truecolor" || v == "24bit")
            .unwrap_or(false);
        AsciiLogoRenderer { rows, span, effect, pause, truecolor }
    }

    /// Emit 24-bit colours regardless of what the environment says.
    pub fn force_truecolor(&mut self) {
        self.truecolor = true;
    }

    pub fn width(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }

    /// The plain logo, one SGR-styled string per row.
    pub fn rest_lines(&self) -> Vec<String> {
        self.lines_with(|_, _, _| Look::Plain)
    }

    /// The logo as it looks in frame `idx`, one SGR-styled string per row.
    pub fn frame_lines(&self, idx: usize) -> Vec<String> {
        let Some(effect) = self.effect else {
            return self.rest_lines();
        };
        let (frames, _) = effect.timing();
        match effect {
            AsciiEffect::Shine => {
                // Frame 0 and the pause frame are plain; 1..=frames is the sweep.
                if idx == 0 || idx > frames {
                    return self.rest_lines();
                }
                let t = (idx - 1) as f32 / (frames - 1) as f32;
                let centre = -BAND + t * (self.span + 2.0 * BAND);
                self.lines_with(|x, y, _| {
                    let d = (x as f32 + y as f32 * SLANT - centre).abs();
                    Look::Glow((1.0 - d / BAND).max(0.0))
                })
            }
            AsciiEffect::Rainbow => {
                let turn = 360.0 * (idx % frames) as f32 / frames as f32;
                self.lines_with(|x, y, cell| {
                    let hue = ((x as f32 + y as f32 * SLANT) * 7.0 - turn).rem_euclid(360.0);
                    if self.truecolor {
                        Look::Rgb(cell.ch, hsl_to_rgb(hue, 0.85, 0.62))
                    } else {
                        const WHEEL: [u8; 6] = [31, 33, 32, 36, 34, 35];
                        Look::Palette(cell.ch, WHEEL[(hue / 60.0) as usize % 6])
                    }
                })
            }
            AsciiEffect::Matrix => {
                if idx >= frames {
                    return self.rest_lines();
                }
                let progress = idx as f32 / (frames - 1) as f32;
                let height = self.rows.len().max(1) as f32;
                self.lines_with(|x, y, _| {
                    // Each cell settles at its own moment: later further down,
                    // with some scatter so the front isn't a straight line.
                    let settle = 0.25 + y as f32 / height * 0.5 + hash(x, y, 0) * 0.22;
                    if progress >= settle {
                        Look::Plain
                    } else if progress >= settle - 0.25 {
                        let glyph = MATRIX_GLYPHS
                            [(hash(x, y, idx + 1) * MATRIX_GLYPHS.len() as f32) as usize
                                % MATRIX_GLYPHS.len()] as char;
                        // The leading edge of the rain is almost white.
                        let head = progress < settle - 0.2;
                        match (self.truecolor, head) {
                            (true, true) => Look::Rgb(glyph, (210, 255, 220)),
                            (true, false) => Look::Rgb(glyph, (60, 220, 110)),
                            (false, true) => Look::Palette(glyph, 97),
                            (false, false) => Look::Palette(glyph, 32),
                        }
                    } else {
                        Look::Blank
                    }
                })
            }
        }
    }

    fn lines_with(&self, look: impl Fn(usize, usize, &Cell) -> Look) -> Vec<String> {
        self.rows
            .iter()
            .enumerate()
            .map(|(y, row)| {
                let mut line = String::new();
                let mut current = String::new();
                for (x, cell) in row.iter().enumerate() {
                    if cell.ch == ' ' {
                        line.push(' ');
                        continue;
                    }
                    let (ch, style) = match look(x, y, cell) {
                        Look::Plain => (cell.ch, self.glow_style(cell.color, 0.0)),
                        Look::Glow(g) => (cell.ch, self.glow_style(cell.color, g)),
                        Look::Rgb(ch, (r, g, b)) => (ch, format!("\x1b[0;1;38;2;{r};{g};{b}m")),
                        Look::Palette(ch, code) => (ch, format!("\x1b[0;1;{code}m")),
                        Look::Blank => {
                            line.push(' ');
                            continue;
                        }
                    };
                    if style != current {
                        line.push_str(&style);
                        current = style;
                    }
                    line.push(ch);
                }
                line.push_str("\x1b[0m");
                line
            })
            .collect()
    }

    /// SGR sequence for a cell of base colour `color` lit by `glow` (0..=1).
    fn glow_style(&self, color: u8, glow: f32) -> String {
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

    /// How long frame `frame_idx` stays on screen.
    pub fn frame_delay(&self, frame_idx: usize) -> Duration {
        let Some(effect) = self.effect else {
            return Duration::from_millis(100);
        };
        let (frames, delay) = effect.timing();
        match self.pause {
            Some(pause) if effect != AsciiEffect::Rainbow && frame_idx > frames => pause,
            _ => delay,
        }
    }

    fn paint(&self, out: &mut dyn Write, lines: &[String]) -> Result<()> {
        let mut buf = String::from("\x1b[?2026h");
        for (y, line) in lines.iter().enumerate() {
            buf.push_str("\x1b8");
            if y > 0 {
                buf.push_str(&format!("\x1b[{y}B"));
            }
            buf.push_str(line);
        }
        buf.push_str("\x1b8\x1b[?2026l");
        out.write_all(buf.as_bytes())?;
        Ok(())
    }
}

impl Renderer for AsciiLogoRenderer {
    fn render_frame(&mut self, out: &mut dyn Write, frame_idx: usize) -> Result<Duration> {
        self.paint(out, &self.frame_lines(frame_idx))?;
        Ok(self.frame_delay(frame_idx))
    }

    fn frame_count(&self) -> usize {
        match self.effect {
            None => 1,
            // Seamless loop: every frame is part of the cycle.
            Some(e @ AsciiEffect::Rainbow) => e.timing().0,
            // The pass, a plain frame, and when looping forever one more
            // plain frame that is held for the pause.
            Some(e) => e.timing().0 + 1 + usize::from(self.pause.is_some()),
        }
    }

    fn render_rest(&mut self, out: &mut dyn Write) -> Result<()> {
        self.paint(out, &self.rest_lines())
    }
}

/// Stable pseudo-random value in 0..1 for a cell (and frame).
fn hash(x: usize, y: usize, salt: usize) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ (salt as u32).wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h >> 8) as f32 / (1u32 << 24) as f32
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

    /// Printable text of some output, without escape sequences.
    fn strip(s: &str) -> String {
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

    fn renderer(effect: AsciiEffect, pause: Option<Duration>) -> AsciiLogoRenderer {
        let mut r = AsciiLogoRenderer::new(crate::logo::ALL[0], Some(effect), pause);
        r.force_truecolor();
        r
    }

    #[test]
    fn parses_colours() {
        let cells = parse_line("\x1b[1;36mab\x1b[1;31mc \x1b[0m  ");
        let got: Vec<(char, u8)> = cells.iter().map(|c| (c.ch, c.color)).collect();
        assert_eq!(got, [('a', 36), ('b', 36), ('c', 31)]);
    }

    #[test]
    fn rest_is_the_stored_logo_for_every_logo() {
        for logo in crate::logo::ALL {
            let r = AsciiLogoRenderer::new(logo, Some(AsciiEffect::Shine), None);
            let want: Vec<String> =
                logo.lines.iter().map(|l| strip(l).trim_end().to_string()).collect();
            let got: Vec<String> = r.rest_lines().iter().map(|l| strip(l)).collect();
            assert_eq!(got, want, "{}", logo.name);
        }
    }

    #[test]
    fn shine_and_rainbow_recolour_without_touching_the_text() {
        for effect in [AsciiEffect::Shine, AsciiEffect::Rainbow] {
            let r = renderer(effect, None);
            let rest: Vec<String> = r.rest_lines().iter().map(|l| strip(l)).collect();
            let mut recoloured = false;
            for i in 0..r.frame_count() {
                let lines = r.frame_lines(i);
                assert_eq!(lines.iter().map(|l| strip(l)).collect::<Vec<_>>(), rest);
                recoloured |= lines != r.rest_lines();
            }
            assert!(recoloured, "{effect:?}");
        }
    }

    #[test]
    fn shine_rests_between_sweeps_when_looping_forever() {
        let r = renderer(AsciiEffect::Shine, Some(Duration::from_secs(1)));
        let last = r.frame_count() - 1;
        assert_eq!(r.frame_lines(0), r.rest_lines());
        assert_eq!(r.frame_lines(last), r.rest_lines());
        assert_eq!(r.frame_delay(last), Duration::from_secs(1));
        assert!(r.frame_delay(3) < Duration::from_millis(100));
    }

    #[test]
    fn matrix_starts_empty_and_settles_into_the_logo() {
        let r = renderer(AsciiEffect::Matrix, None);
        let ink = |lines: &[String]| -> usize {
            lines.iter().map(|l| strip(l).chars().filter(|c| *c != ' ').count()).sum()
        };
        let full = ink(&r.rest_lines());
        assert!(ink(&r.frame_lines(0)) < full / 4);
        assert_eq!(r.frame_lines(r.frame_count() - 1), r.rest_lines());
        // Row widths never change, so nothing stale is left on screen.
        for i in 0..r.frame_count() {
            for (line, rest) in r.frame_lines(i).iter().zip(r.rest_lines()) {
                assert_eq!(strip(line).chars().count(), strip(&rest).chars().count());
            }
        }
    }

    #[test]
    fn no_effect_means_one_plain_frame() {
        let mut r = AsciiLogoRenderer::new(crate::logo::ALL[0], None, None);
        assert_eq!(r.frame_count(), 1);
        let (mut a, mut b) = (Vec::new(), Vec::new());
        r.render_frame(&mut a, 0).unwrap();
        r.render_rest(&mut b).unwrap();
        assert_eq!(a, b);
    }
}
