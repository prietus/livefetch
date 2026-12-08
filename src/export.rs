//! `--export`: draw what livefetch would show in a terminal into an image
//! file instead, as a looping animation. No terminal is involved, so the text
//! is rasterised here with a small bundled bitmap font and a fixed palette.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use image::imageops::FilterType;
use image::{GrayImage, Rgb, RgbImage, RgbaImage};

use crate::config::Config;
use crate::image::ImageAsset;
use crate::info;
use crate::layout;
use crate::logo::Logo;
use crate::terminal::renderers::{AsciiEffect, AsciiLogoRenderer, Renderer};

/// Size of a character cell of the bundled font, in pixels.
const CELL_W: u32 = 12;
const CELL_H: u32 = 26;
/// Cells per row in the font atlas.
const ATLAS_COLS: u32 = 32;
/// Empty border around the content, in cells.
const MARGIN: u32 = 1;

type Colour = [u8; 3];
const BACKGROUND: Colour = [30, 30, 46];
const FOREGROUND: Colour = [205, 214, 244];
/// The 16 ANSI colours.
const PALETTE: [Colour; 16] = [
    [69, 71, 90],
    [243, 139, 168],
    [166, 227, 161],
    [249, 226, 175],
    [137, 180, 250],
    [245, 194, 231],
    [148, 226, 213],
    [186, 194, 222],
    [88, 91, 112],
    [243, 139, 168],
    [166, 227, 161],
    [249, 226, 175],
    [137, 180, 250],
    [245, 194, 231],
    [148, 226, 213],
    [166, 173, 200],
];

pub fn run(
    cfg: &Config,
    info: &[info::InfoLine],
    image: Option<ImageAsset>,
    ascii_logo: Option<&'static Logo>,
    path: &Path,
) -> Result<()> {
    let format = Format::from_path(path)?;
    let font = Font::load()?;

    // The bundled font has no icon glyphs.
    let mut cfg = cfg.clone();
    cfg.icons = layout::Icons::Off;
    let cfg = &cfg;
    let dominant = image.as_ref().and_then(|a| crate::image::accent::dominant(&a.frames[0]));
    let accents = layout::Accents::new(cfg, dominant, true);
    let info_lines = layout::compose(info, &accents, cfg, None);
    let info_rows = info_lines.len() as u32;
    let info_width = info_lines.iter().map(|l| visible_width(l)).max().unwrap_or(0) as u32;

    let ascii = ascii_logo.filter(|_| image.is_none()).map(|logo| {
        let effect = AsciiEffect::from_effect(cfg.effect).filter(|_| cfg.animate);
        let particles = cfg.particles.filter(|_| cfg.animate);
        let mut r = AsciiLogoRenderer::new(logo, effect, None).with_particles(particles);
        r.force_truecolor();
        r
    });

    let logo_cols = match (&image, &ascii) {
        (Some(_), _) => cfg.image_cols as u32,
        (None, Some(r)) => r.width() as u32,
        (None, None) => 0,
    };
    let logo_rows = match (&image, &ascii) {
        (Some(asset), _) => layout::compute_image_rows(
            asset.frames[0].width as f32 / asset.frames[0].height.max(1) as f32,
            logo_cols as u16,
            (CELL_W as u16, CELL_H as u16),
            if cfg.logo_position == layout::LogoPosition::Top { 0 } else { info_rows as u16 },
        ) as u32,
        (None, Some(r)) => r.rest_lines().len() as u32,
        (None, None) => 0,
    };
    let placed = layout::place(
        cfg.logo_position,
        cfg.gap,
        (logo_cols as u16, logo_rows as u16),
        (info_width as u16, info_rows as u16),
    );
    let (info_col, info_row) = (placed.info.0 as u32 + MARGIN, placed.info.1 as u32 + MARGIN);
    let (logo_col, logo_row) = (placed.logo.0 as u32 + MARGIN, placed.logo.1 as u32 + MARGIN);
    let cols = placed.cols as u32 + 2 * MARGIN;
    let rows = placed.rows as u32 + 2 * MARGIN;

    // Everything but the logo is the same in every frame.
    let mut base = Canvas::new(cols, rows);
    for (i, line) in info_lines.iter().enumerate() {
        base.draw_line(&font, info_col, info_row + i as u32, line);
    }

    let mut frames: Vec<(RgbImage, Duration)> = Vec::new();
    match (image, ascii) {
        (Some(asset), _) => {
            let animated = cfg.animate && asset.frames.len() > 1;
            let count = if animated { asset.frames.len() } else { 1 };
            for frame in &asset.frames[..count] {
                let mut canvas = base.clone();
                canvas.draw_picture(frame, logo_col, logo_row, logo_cols, logo_rows);
                frames.push((canvas.pixels, frame.delay));
            }
        }
        (None, Some(renderer)) => {
            let count = renderer.frame_count();
            for idx in 0..count {
                let mut canvas = base.clone();
                for (y, line) in renderer.frame_lines(idx).iter().enumerate() {
                    canvas.draw_line(&font, logo_col, logo_row + y as u32, line);
                }
                frames.push((canvas.pixels, renderer.frame_delay(idx)));
            }
        }
        (None, None) => frames.push((base.pixels, Duration::from_millis(100))),
    }
    if frames.len() > 1 {
        // Let the eye rest on the finished picture before the loop restarts.
        if let Some(last) = frames.last_mut() {
            last.1 = last.1.max(Duration::from_millis(900));
        }
    }

    let (width, height) = frames[0].0.dimensions();
    let bytes = match format {
        Format::Png => encode_png(&frames[0].0)?,
        Format::Gif => encode_gif(&frames)?,
        Format::Webp => encode_webp(&frames)?,
    };
    std::fs::write(path, &bytes).with_context(|| format!("writing {}", path.display()))?;
    let shown = if format == Format::Png { 1 } else { frames.len() };
    println!(
        "Wrote {} ({width}x{height}, {shown} frame{}, {} KB)",
        path.display(),
        if shown == 1 { "" } else { "s" },
        bytes.len().div_ceil(1024)
    );
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Format {
    Png,
    Gif,
    Webp,
}

impl Format {
    fn from_path(path: &Path) -> Result<Self> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        match ext.as_str() {
            "png" => Ok(Format::Png),
            "gif" => Ok(Format::Gif),
            "webp" => Ok(Format::Webp),
            _ => bail!("--export needs a .webp, .gif or .png file name"),
        }
    }
}

fn encode_png(frame: &RgbImage) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    frame.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)?;
    Ok(buf)
}

fn encode_gif(frames: &[(RgbImage, Duration)]) -> Result<Vec<u8>> {
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, DynamicImage, Frame};

    let mut buf = Vec::new();
    {
        let mut enc = GifEncoder::new_with_speed(&mut buf, 10);
        enc.set_repeat(Repeat::Infinite)?;
        for (pixels, delay) in frames {
            let rgba = DynamicImage::ImageRgb8(pixels.clone()).into_rgba8();
            // GIF timing has a resolution of 10 ms.
            let ms = (delay.as_millis() as u32).max(20);
            enc.encode_frame(Frame::from_parts(rgba, 0, 0, Delay::from_numer_denom_ms(ms, 1)))?;
        }
    }
    Ok(buf)
}

fn encode_webp(frames: &[(RgbImage, Duration)]) -> Result<Vec<u8>> {
    use image::DynamicImage;

    let mut enc = webp_animation::Encoder::new(frames[0].0.dimensions())
        .map_err(|e| anyhow!("webp encoder: {e:?}"))?;
    let mut timestamp = 0i32;
    for (pixels, delay) in frames {
        let rgba = DynamicImage::ImageRgb8(pixels.clone()).into_rgba8();
        enc.add_frame(rgba.as_raw(), timestamp).map_err(|e| anyhow!("webp frame: {e:?}"))?;
        timestamp += delay.as_millis() as i32;
    }
    let data = enc.finalize(timestamp).map_err(|e| anyhow!("webp finalize: {e:?}"))?;
    Ok(data.to_vec())
}

/// The bundled bitmap font: one atlas per weight, cells in the order of
/// `chars.txt`. Rasterised from JetBrains Mono (see THIRD-PARTY-LICENSES).
struct Font {
    regular: GrayImage,
    bold: GrayImage,
    index: HashMap<char, u32>,
}

impl Font {
    fn load() -> Result<Self> {
        let atlas = |bytes: &[u8]| -> Result<GrayImage> {
            Ok(image::load_from_memory(bytes).context("decoding bundled font")?.to_luma8())
        };
        Ok(Font {
            regular: atlas(include_bytes!("../assets/font/regular.png"))?,
            bold: atlas(include_bytes!("../assets/font/bold.png"))?,
            index: include_str!("../assets/font/chars.txt")
                .chars()
                .enumerate()
                .map(|(i, c)| (c, i as u32))
                .collect(),
        })
    }
}

#[derive(Clone)]
struct Canvas {
    pixels: RgbImage,
}

/// Text attributes set by SGR escape sequences.
#[derive(Clone, Copy)]
struct Style {
    fg: Option<Colour>,
    bg: Option<Colour>,
    bold: bool,
    dim: bool,
}

impl Style {
    const PLAIN: Style = Style { fg: None, bg: None, bold: false, dim: false };

    /// Apply the parameters of one `ESC [ ... m` sequence.
    fn apply(&mut self, params: &str) {
        let codes: Vec<u16> = params.split(';').map(|p| p.parse().unwrap_or(0)).collect();
        let mut i = 0;
        while i < codes.len() {
            let code = codes[i];
            match code {
                0 => *self = Style::PLAIN,
                1 => self.bold = true,
                2 => self.dim = true,
                22 => (self.bold, self.dim) = (false, false),
                30..=37 => self.fg = Some(PALETTE[(code - 30) as usize]),
                90..=97 => self.fg = Some(PALETTE[(code - 90 + 8) as usize]),
                39 => self.fg = None,
                40..=47 => self.bg = Some(PALETTE[(code - 40) as usize]),
                100..=107 => self.bg = Some(PALETTE[(code - 100 + 8) as usize]),
                49 => self.bg = None,
                38 | 48 => {
                    let colour = match codes.get(i + 1) {
                        Some(2) if i + 4 < codes.len() => {
                            let c = [codes[i + 2] as u8, codes[i + 3] as u8, codes[i + 4] as u8];
                            i += 4;
                            Some(c)
                        }
                        Some(5) if i + 2 < codes.len() => {
                            let c = indexed_colour(codes[i + 2] as u8);
                            i += 2;
                            Some(c)
                        }
                        _ => None,
                    };
                    if code == 38 {
                        self.fg = colour.or(self.fg);
                    } else {
                        self.bg = colour.or(self.bg);
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }
}

/// Colour `n` of the xterm 256-colour table.
fn indexed_colour(n: u8) -> Colour {
    match n {
        0..=15 => PALETTE[n as usize],
        16..=231 => {
            let n = n - 16;
            let level = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
            [level(n / 36), level(n / 6 % 6), level(n % 6)]
        }
        _ => [8 + 10 * (n - 232); 3],
    }
}

fn mix(a: Colour, b: Colour, t: f32) -> Colour {
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8)
}

impl Canvas {
    fn new(cols: u32, rows: u32) -> Self {
        Canvas { pixels: RgbImage::from_pixel(cols * CELL_W, rows * CELL_H, Rgb(BACKGROUND)) }
    }

    /// Draw one SGR-styled line of text starting at cell (`col`, `row`).
    fn draw_line(&mut self, font: &Font, col: u32, row: u32, line: &str) {
        let mut style = Style::PLAIN;
        let mut x = col;
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            if c == '\x1b' {
                let seq: String = chars.by_ref().take_while(|d| !d.is_ascii_alphabetic()).collect();
                // `take_while` swallowed the final letter; every sequence our
                // own output contains is an SGR one.
                style.apply(seq.trim_start_matches('['));
                continue;
            }
            self.draw_cell(font, x, row, c, style);
            x += 1;
        }
    }

    fn draw_cell(&mut self, font: &Font, col: u32, row: u32, c: char, style: Style) {
        let (x0, y0) = (col * CELL_W, row * CELL_H);
        if x0 + CELL_W > self.pixels.width() || y0 + CELL_H > self.pixels.height() {
            return;
        }
        let bg = style.bg.unwrap_or(BACKGROUND);
        let mut fg = style.fg.unwrap_or(FOREGROUND);
        if style.dim {
            fg = mix(fg, bg, 0.5);
        }

        // How much ink each pixel of the cell gets, 0..=255.
        let coverage: Box<dyn Fn(u32, u32) -> u8> = match c {
            // Block and line characters are drawn geometrically so they meet
            // their neighbours without gaps.
            '█' => Box::new(|_, _| 255),
            '░' => Box::new(|_, _| 70),
            '▒' => Box::new(|_, _| 128),
            '▓' => Box::new(|_, _| 190),
            '▀' => Box::new(|_, y| if y < CELL_H / 2 { 255 } else { 0 }),
            '▄' => Box::new(|_, y| if y >= CELL_H / 2 { 255 } else { 0 }),
            '─' => Box::new(|_, y| if y == CELL_H / 2 || y == CELL_H / 2 - 1 { 255 } else { 0 }),
            // Frame pieces: straight strokes through the middle of the cell
            // (rounded corners are drawn square).
            '│' | '╭' | '╮' | '╰' | '╯' | '┌' | '┐' | '└' | '┘' => {
                let (up, down, left, right) = match c {
                    '│' => (true, true, false, false),
                    '╭' | '┌' => (false, true, false, true),
                    '╮' | '┐' => (false, true, true, false),
                    '╰' | '└' => (true, false, false, true),
                    _ => (true, false, true, false),
                };
                let (mx, my) = (CELL_W / 2, CELL_H / 2);
                Box::new(move |x, y| {
                    let on_v = (x == mx || x == mx - 1) && ((up && y <= my) || (down && y >= my - 1));
                    let on_h = (y == my || y == my - 1) && ((left && x <= mx) || (right && x >= mx - 1));
                    if on_v || on_h { 255 } else { 0 }
                })
            }
            '━' => Box::new(|_, y| if y.abs_diff(CELL_H / 2) <= 2 { 255 } else { 0 }),
            '●' => Box::new(|x, y| {
                // A disc, antialiased over one pixel at the rim.
                let (dx, dy) = (x as f32 + 0.5 - CELL_W as f32 / 2.0, y as f32 + 0.5 - CELL_H as f32 / 2.0);
                let edge = CELL_W as f32 / 2.0 - 0.5 - (dx * dx + dy * dy).sqrt();
                (edge.clamp(0.0, 1.0) * 255.0) as u8
            }),
            ' ' => Box::new(|_, _| 0),
            _ => {
                // Unknown characters fall back to `?`.
                let idx = font.index.get(&c).or_else(|| font.index.get(&'?')).copied().unwrap_or(0);
                let atlas = if style.bold { &font.bold } else { &font.regular };
                let (ax, ay) = (idx % ATLAS_COLS * CELL_W, idx / ATLAS_COLS * CELL_H);
                Box::new(move |x, y| atlas.get_pixel(ax + x, ay + y).0[0])
            }
        };
        for y in 0..CELL_H {
            for x in 0..CELL_W {
                let ink = coverage(x, y) as f32 / 255.0;
                self.pixels.put_pixel(x0 + x, y0 + y, Rgb(mix(bg, fg, ink)));
            }
        }
    }

    /// Draw a picture scaled to fit a box of `cols` x `rows` cells whose
    /// top-left cell is (`col`, `row`), blended over what is there.
    fn draw_picture(&mut self, frame: &crate::image::Frame, col: u32, row: u32, cols: u32, rows: u32) {
        let Some(src) = RgbaImage::from_raw(frame.width, frame.height, frame.rgba.clone()) else {
            return;
        };
        let (max_w, max_h) = (cols * CELL_W, rows * CELL_H);
        let aspect = frame.width as f32 / frame.height as f32;
        let mut w = max_w;
        let mut h = (w as f32 / aspect).round() as u32;
        if h > max_h {
            h = max_h;
            w = (h as f32 * aspect).round() as u32;
        }
        let scaled = image::imageops::resize(&src, w.max(1), h.max(1), FilterType::Lanczos3);
        let (x0, y0) = (col * CELL_W, row * CELL_H);
        for (x, y, p) in scaled.enumerate_pixels() {
            let (px, py) = (x0 + x, y0 + y);
            if px >= self.pixels.width() || py >= self.pixels.height() {
                continue;
            }
            let under = self.pixels.get_pixel(px, py).0;
            let over = [p.0[0], p.0[1], p.0[2]];
            self.pixels.put_pixel(px, py, Rgb(mix(under, over, p.0[3] as f32 / 255.0)));
        }
    }
}

/// Number of printable characters in an SGR-styled line.
fn visible_width(line: &str) -> usize {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sgr_sets_and_resets_attributes() {
        let mut s = Style::PLAIN;
        s.apply("1;38;2;10;20;30");
        assert!(s.bold);
        assert_eq!(s.fg, Some([10, 20, 30]));
        s.apply("42");
        assert_eq!(s.bg, Some(PALETTE[2]));
        s.apply("38;5;196");
        assert_eq!(s.fg, Some([255, 0, 0]));
        s.apply("0");
        assert!(!s.bold && s.fg.is_none() && s.bg.is_none());
    }

    #[test]
    fn text_is_drawn_in_its_colour_and_stays_in_its_cells() {
        let font = Font::load().unwrap();
        let mut canvas = Canvas::new(4, 1);
        canvas.draw_line(&font, 1, 0, "\x1b[38;2;255;0;0mM\x1b[0m \x1b[44m \x1b[0m");
        let count = |x0: u32, pred: &dyn Fn([u8; 3]) -> bool| {
            (0..CELL_H)
                .flat_map(|y| (x0..x0 + CELL_W).map(move |x| (x, y)))
                .filter(|&(x, y)| pred(canvas.pixels.get_pixel(x, y).0))
                .count()
        };
        // Cell 0 untouched, cell 1 has red ink, cell 3 is a blue block.
        assert_eq!(count(0, &|p| p != BACKGROUND), 0);
        assert!(count(CELL_W, &|p| p == [255, 0, 0]) > 20);
        assert_eq!(count(3 * CELL_W, &|p| p == PALETTE[4]), (CELL_W * CELL_H) as usize);
    }

    #[test]
    fn width_ignores_escapes() {
        assert_eq!(visible_width("\x1b[1;36mOS\x1b[0m: Arch"), 8);
    }

    #[test]
    fn format_comes_from_the_extension() {
        assert_eq!(Format::from_path(Path::new("a/b.WebP")).unwrap(), Format::Webp);
        assert!(Format::from_path(Path::new("demo.mp4")).is_err());
    }
}
