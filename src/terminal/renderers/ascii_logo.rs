use std::io::Write;
use std::time::Duration;

use anyhow::Result;

use crate::image::accent::hsl_to_rgb;
use crate::image::{Effect, Particles};
use crate::logo::Logo;

use super::Renderer;

/// How far a band or gradient leans: columns of offset per row.
const SLANT: f32 = 0.6;
/// Half-width of the shine band, in columns.
const BAND: f32 = 7.0;
const MATRIX_GLYPHS: &[u8] = b"01<>/\\|=+*#$%&@";
const GLITCH_GLYPHS: &[u8] = b"#%&@$/\\|<>=~^";

/// The animations the ASCII logo knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AsciiEffect {
    /// A slanted band of light sweeps across, brightening the logo's colours.
    Shine,
    /// A colour-wheel gradient scrolls through the logo.
    Rainbow,
    /// Green characters rain down and settle into the logo.
    Matrix,
    /// Ripples of light run through the logo without end.
    Wave,
    /// Bursts of shifted rows and scrambled characters.
    Glitch,
    /// The logo is written out character by character.
    Type,
}

impl AsciiEffect {
    /// The ASCII counterpart of an `--effect`; image-only ones give the shine.
    pub fn from_effect(effect: Option<Effect>) -> Option<Self> {
        match effect {
            Some(Effect::None) => None,
            Some(Effect::Rainbow) => Some(AsciiEffect::Rainbow),
            Some(Effect::Matrix) => Some(AsciiEffect::Matrix),
            Some(Effect::Wave) => Some(AsciiEffect::Wave),
            Some(Effect::Glitch) => Some(AsciiEffect::Glitch),
            Some(Effect::Type) => Some(AsciiEffect::Type),
            _ => Some(AsciiEffect::Shine),
        }
    }

    /// Frames of one pass and how long each stays up.
    fn timing(self) -> (usize, Duration) {
        match self {
            AsciiEffect::Shine => (24, Duration::from_millis(35)),
            AsciiEffect::Rainbow => (36, Duration::from_millis(45)),
            AsciiEffect::Matrix => (34, Duration::from_millis(45)),
            AsciiEffect::Wave => (32, Duration::from_millis(45)),
            AsciiEffect::Glitch => (36, Duration::from_millis(50)),
            AsciiEffect::Type => (44, Duration::from_millis(30)),
        }
    }

    /// Every frame is part of an endless cycle: no plain frame to rest on
    /// between passes.
    fn seamless(self) -> bool {
        matches!(self, AsciiEffect::Rainbow | AsciiEffect::Wave)
    }
}

/// Frames in a loop of particles over an otherwise still logo.
const PARTICLE_FRAMES: usize = 40;
const PARTICLE_DELAY: Duration = Duration::from_millis(60);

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
    particles: Option<Particles>,
    /// Frames drawn so far: particles keep falling across loops.
    tick: usize,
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

/// A character and the SGR sequence it is drawn with (none for a blank).
type Styled = (char, String);
const BLANK: Styled = (' ', String::new());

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
        AsciiLogoRenderer { rows, span, effect, particles: None, tick: 0, pause, truecolor }
    }

    /// Let snow, rain or sparks drift over the logo.
    pub fn with_particles(mut self, particles: Option<Particles>) -> Self {
        self.particles = particles;
        self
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
        to_lines(&self.rest_grid(), None)
    }

    /// The logo as it looks in frame `idx`, one SGR-styled string per row.
    pub fn frame_lines(&self, idx: usize) -> Vec<String> {
        to_lines(&self.frame_grid(idx, idx), None)
    }

    fn rest_grid(&self) -> Vec<Vec<Styled>> {
        self.grid_with(&self.rows, |_, _, _| Look::Plain)
    }

    /// Frame `idx` of the effect with the particles where they are after
    /// `tick` frames.
    fn frame_grid(&self, idx: usize, tick: usize) -> Vec<Vec<Styled>> {
        let mut grid = self.effect_grid(idx);
        if let Some(kind) = self.particles {
            self.add_particles(&mut grid, kind, tick);
        }
        grid
    }

    fn effect_grid(&self, idx: usize) -> Vec<Vec<Styled>> {
        let Some(effect) = self.effect else {
            return self.rest_grid();
        };
        let (frames, _) = effect.timing();
        match effect {
            AsciiEffect::Shine => {
                // Frame 0 and the pause frame are plain; 1..=frames is the sweep.
                if idx == 0 || idx > frames {
                    return self.rest_grid();
                }
                let t = (idx - 1) as f32 / (frames - 1) as f32;
                let centre = -BAND + t * (self.span + 2.0 * BAND);
                self.grid_with(&self.rows, |x, y, _| {
                    let d = (x as f32 + y as f32 * SLANT - centre).abs();
                    Look::Glow((1.0 - d / BAND).max(0.0))
                })
            }
            AsciiEffect::Rainbow => {
                let turn = 360.0 * (idx % frames) as f32 / frames as f32;
                self.grid_with(&self.rows, |x, y, cell| {
                    let hue = ((x as f32 + y as f32 * SLANT) * 7.0 - turn).rem_euclid(360.0);
                    if self.truecolor {
                        Look::Rgb(cell.ch, hsl_to_rgb(hue, 0.85, 0.62))
                    } else {
                        const WHEEL: [u8; 6] = [31, 33, 32, 36, 34, 35];
                        Look::Palette(cell.ch, WHEEL[(hue / 60.0) as usize % 6])
                    }
                })
            }
            AsciiEffect::Wave => {
                // Crests a fixed distance apart travel along the slant.
                const WAVELENGTH: f32 = 16.0;
                let phase = (idx % frames) as f32 / frames as f32;
                self.grid_with(&self.rows, |x, y, _| {
                    let along = (x as f32 + y as f32 * SLANT) / WAVELENGTH - phase;
                    let crest = 0.5 + 0.5 * (2.0 * std::f32::consts::PI * along).cos();
                    Look::Glow(crest.powi(3) * 0.85)
                })
            }
            AsciiEffect::Matrix => {
                if idx >= frames {
                    return self.rest_grid();
                }
                let progress = idx as f32 / (frames - 1) as f32;
                let height = self.rows.len().max(1) as f32;
                self.grid_with(&self.rows, |x, y, _| {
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
            AsciiEffect::Glitch => {
                // Three short bursts per pass; clean the rest of the time
                // (and on frame 0, which is what a snapshot shows).
                if !matches!(idx, 5..=7 | 16..=17 | 26..=29) {
                    return self.rest_grid();
                }
                let width = self.width();
                // Some rows slide sideways, never past the logo's own width.
                let shifted: Vec<Vec<Cell>> = self
                    .rows
                    .iter()
                    .enumerate()
                    .map(|(y, row)| {
                        if hash(0, y, idx) > 0.4 {
                            return row.clone();
                        }
                        let by = (hash(1, y, idx) * 7.0) as i32 - 3;
                        let blank = Cell { ch: ' ', color: 0 };
                        let mut out: Vec<Cell> = if by >= 0 {
                            std::iter::repeat(blank).take(by as usize).chain(row.iter().copied()).collect()
                        } else {
                            row.iter().copied().skip(by.unsigned_abs() as usize).collect()
                        };
                        out.truncate(width);
                        out
                    })
                    .collect();
                self.grid_with(&shifted, |x, y, cell| {
                    // A few characters are replaced, in the colours a
                    // misaligned picture tube would give.
                    let roll = hash(x, y, idx + 100);
                    if roll > 0.14 {
                        return Look::Plain;
                    }
                    let glyph = GLITCH_GLYPHS[(hash(x, y, idx + 200) * GLITCH_GLYPHS.len() as f32) as usize
                        % GLITCH_GLYPHS.len()] as char;
                    let ch = if roll < 0.07 { glyph } else { cell.ch };
                    match (self.truecolor, roll < 0.035) {
                        (true, true) => Look::Rgb(ch, (255, 70, 130)),
                        (true, false) => Look::Rgb(ch, (70, 230, 255)),
                        (false, true) => Look::Palette(ch, 35),
                        (false, false) => Look::Palette(ch, 36),
                    }
                })
            }
            AsciiEffect::Type => {
                if idx >= frames {
                    return self.rest_grid();
                }
                // Characters appear in reading order; the newest one glows
                // like a cursor.
                let total: usize =
                    self.rows.iter().map(|r| r.iter().filter(|c| c.ch != ' ').count()).sum();
                let written = total * (idx + 1) / frames;
                let mut before = Vec::with_capacity(self.rows.len());
                let mut seen = 0;
                for row in &self.rows {
                    before.push(seen);
                    seen += row.iter().filter(|c| c.ch != ' ').count();
                }
                self.grid_with(&self.rows, |x, y, _| {
                    let nth = before[y] + self.rows[y][..x].iter().filter(|c| c.ch != ' ').count();
                    if nth + 1 == written {
                        Look::Glow(1.0)
                    } else if nth < written {
                        Look::Plain
                    } else {
                        Look::Blank
                    }
                })
            }
        }
    }

    /// Put the particles of `kind` on the grid, wherever they are `tick`
    /// frames in. They fall through blanks and across the logo alike.
    fn add_particles(&self, grid: &mut [Vec<Styled>], kind: Particles, tick: usize) {
        let (width, height) = (self.width(), grid.len());
        if width == 0 || height == 0 {
            return;
        }
        let count = (width * height / 26).max(4);
        for i in 0..count {
            let near = i % 3 == 0;
            // Rows per frame.
            let speed = match kind {
                Particles::Snow => if near { 0.26 } else { 0.16 },
                Particles::Rain => 0.9 + hash(i, 2, 0) * 0.5,
                Particles::Sparks => 0.22 + hash(i, 2, 0) * 0.2,
            };
            let travelled = hash(i, 1, 0) * height as f32 + speed * tick as f32;
            let fall = travelled.rem_euclid(height as f32);
            let mut x = hash(i, 0, 0) * width as f32;
            let (y, glyph, style): (f32, char, &str) = match kind {
                Particles::Snow => {
                    x += (tick as f32 * 0.12 + i as f32).sin() * 1.2;
                    if near {
                        (fall, '*', "\x1b[0;1;97m")
                    } else {
                        (fall, '.', "\x1b[0;37m")
                    }
                }
                Particles::Rain => {
                    // Slanting a little to the left as it comes down.
                    x -= fall * 0.25;
                    (fall, if near { '|' } else { '\'' }, "\x1b[0;94m")
                }
                Particles::Sparks => {
                    x += (tick as f32 * 0.2 + i as f32).sin() * fall * 0.12;
                    // Rising: hot near the bottom, dying out on the way up.
                    let up = fall / height as f32;
                    let look = if up < 0.35 {
                        ('*', "\x1b[0;1;93m")
                    } else if up < 0.7 {
                        ('+', "\x1b[0;33m")
                    } else {
                        ('.', "\x1b[0;31m")
                    };
                    (height as f32 - 1.0 - fall, look.0, look.1)
                }
            };
            let (col, row) = (x.rem_euclid(width as f32) as usize, y.max(0.0) as usize);
            if let Some(line) = grid.get_mut(row) {
                if line.len() <= col {
                    line.resize(col + 1, BLANK);
                }
                line[col] = (glyph, style.to_string());
            }
        }
    }

    fn grid_with(&self, rows: &[Vec<Cell>], look: impl Fn(usize, usize, &Cell) -> Look) -> Vec<Vec<Styled>> {
        rows.iter()
            .enumerate()
            .map(|(y, row)| {
                row.iter()
                    .enumerate()
                    .map(|(x, cell)| {
                        if cell.ch == ' ' {
                            return BLANK;
                        }
                        match look(x, y, cell) {
                            Look::Plain => (cell.ch, self.glow_style(cell.color, 0.0)),
                            Look::Glow(g) => (cell.ch, self.glow_style(cell.color, g)),
                            Look::Rgb(ch, (r, g, b)) => (ch, format!("\x1b[0;1;38;2;{r};{g};{b}m")),
                            Look::Palette(ch, code) => (ch, format!("\x1b[0;1;{code}m")),
                            Look::Blank => BLANK,
                        }
                    })
                    .collect()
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
            return if self.particles.is_some() { PARTICLE_DELAY } else { Duration::from_millis(100) };
        };
        let (frames, delay) = effect.timing();
        match self.pause {
            // Particles keep moving, so there is no standing still.
            Some(pause) if !effect.seamless() && frame_idx > frames && self.particles.is_none() => pause,
            _ => delay,
        }
    }

    /// Whether frames can differ in which cells they fill, in which case
    /// each paint has to wipe the whole box.
    fn reshapes(&self) -> bool {
        self.particles.is_some() || self.effect == Some(AsciiEffect::Glitch)
    }

    fn paint(&self, out: &mut dyn Write, grid: &[Vec<Styled>]) -> Result<()> {
        let pad = self.reshapes().then(|| self.width());
        let mut buf = String::from("\x1b[?2026h");
        for (y, line) in to_lines(grid, pad).iter().enumerate() {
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

/// One SGR-styled string per row. With `pad`, every row is filled with
/// blanks up to that many columns, wiping whatever an earlier frame left.
fn to_lines(grid: &[Vec<Styled>], pad: Option<usize>) -> Vec<String> {
    grid.iter()
        .map(|row| {
            let mut line = String::new();
            let mut current = "";
            for (ch, style) in row {
                if *ch == ' ' {
                    line.push(' ');
                    continue;
                }
                if style != current {
                    line.push_str(style);
                    current = style;
                }
                line.push(*ch);
            }
            line.push_str("\x1b[0m");
            if let Some(width) = pad {
                line.extend(std::iter::repeat(' ').take(width.saturating_sub(row.len())));
            }
            line
        })
        .collect()
}

impl Renderer for AsciiLogoRenderer {
    fn render_frame(&mut self, out: &mut dyn Write, frame_idx: usize) -> Result<Duration> {
        self.paint(out, &self.frame_grid(frame_idx, self.tick))?;
        self.tick += 1;
        Ok(self.frame_delay(frame_idx))
    }

    fn frame_count(&self) -> usize {
        match self.effect {
            None if self.particles.is_some() => PARTICLE_FRAMES,
            None => 1,
            // Seamless loop: every frame is part of the cycle.
            Some(e) if e.seamless() => e.timing().0,
            // The pass, a plain frame, and when looping forever one more
            // plain frame that is held for the pause.
            Some(e) => e.timing().0 + 1 + usize::from(self.pause.is_some()),
        }
    }

    fn render_rest(&mut self, out: &mut dyn Write) -> Result<()> {
        self.paint(out, &self.rest_grid())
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
    fn wave_loops_and_only_recolours() {
        let r = renderer(AsciiEffect::Wave, Some(Duration::from_secs(1)));
        let rest: Vec<String> = r.rest_lines().iter().map(|l| strip(l)).collect();
        for i in 0..r.frame_count() {
            assert_eq!(r.frame_lines(i).iter().map(|l| strip(l)).collect::<Vec<_>>(), rest);
            // No resting frame: every frame lasts the same.
            assert!(r.frame_delay(i) < Duration::from_millis(100));
        }
        assert_ne!(r.frame_lines(0), r.frame_lines(8));
    }

    #[test]
    fn glitch_disturbs_in_bursts_and_stays_inside_the_logo() {
        let r = renderer(AsciiEffect::Glitch, None);
        let width = r.width();
        let mut disturbed = 0;
        for i in 0..r.frame_count() {
            let lines = r.frame_lines(i);
            assert!(lines.iter().all(|l| strip(l).chars().count() <= width));
            disturbed += usize::from(lines != r.rest_lines());
        }
        assert!((3..=12).contains(&disturbed), "{disturbed}");
        assert_eq!(r.frame_lines(0), r.rest_lines());
        assert_eq!(r.frame_lines(r.frame_count() - 1), r.rest_lines());
    }

    #[test]
    fn typing_writes_the_logo_out_in_order() {
        let r = renderer(AsciiEffect::Type, None);
        let ink = |lines: &[String]| -> usize {
            lines.iter().map(|l| strip(l).chars().filter(|c| *c != ' ').count()).sum()
        };
        let mut last = 0;
        for i in 0..r.frame_count() {
            let now = ink(&r.frame_lines(i));
            assert!(now >= last);
            last = now;
        }
        assert!(ink(&r.frame_lines(0)) < ink(&r.rest_lines()) / 10);
        assert_eq!(r.frame_lines(r.frame_count() - 1), r.rest_lines());
    }

    #[test]
    fn particles_move_stay_in_the_box_and_leave_the_rest_frame_alone() {
        for kind in [Particles::Snow, Particles::Rain, Particles::Sparks] {
            let r = AsciiLogoRenderer::new(crate::logo::ALL[0], None, None).with_particles(Some(kind));
            assert!(r.frame_count() > 1);
            let (width, height) = (r.width(), r.rest_lines().len());
            let mut distinct = std::collections::HashSet::new();
            for i in 0..r.frame_count() {
                let lines = r.frame_lines(i);
                assert_eq!(lines.len(), height);
                assert!(lines.iter().all(|l| strip(l).chars().count() <= width), "{kind:?}");
                distinct.insert(lines);
            }
            assert!(distinct.len() > 10, "{kind:?}");
            assert!(!distinct.contains(&r.rest_lines()));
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
