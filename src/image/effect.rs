//! Procedural animations that turn a single still frame into a looping one.

use std::f32::consts::PI;
use std::time::Duration;

use anyhow::{anyhow, Result};
use image::imageops::FilterType;
use image::RgbaImage;

use super::loader::{Frame, ImageAsset};

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Effect {
    /// Keep the picture still.
    None,
    /// Turn around the vertical axis, like a spinning coin.
    Spin,
    /// A full 3D turn that shows the (mirrored, shaded) back of the picture.
    Flip,
    /// Gently grow and shrink.
    Pulse,
    /// Bob up and down.
    Float,
    /// Bursts of displaced slices and colour fringes.
    Glitch,
    /// Cycle through the colour wheel.
    Rainbow,
    /// A band of light sweeping across (the ASCII logo's default).
    Shine,
    /// ASCII logo only: characters rain down and settle into the logo.
    Matrix,
}

impl Effect {
    pub fn parse(s: &str) -> Result<Self> {
        use clap::ValueEnum;
        let wanted = s.trim().to_ascii_lowercase();
        Self::value_variants()
            .iter()
            .find(|v| v.to_possible_value().is_some_and(|p| p.get_name() == wanted))
            .copied()
            .ok_or_else(|| {
                anyhow!("effect expects none|spin|flip|pulse|float|glitch|rainbow|shine|matrix")
            })
    }
}

/// Replace a still image with the frames of `effect`. Images that are already
/// animated are left alone. Returns true if the asset was changed.
pub fn apply(asset: &mut ImageAsset, effect: Effect) -> bool {
    if asset.frames.len() != 1 {
        return false;
    }
    let src = &asset.frames[0];
    let Some(img) = RgbaImage::from_raw(src.width, src.height, src.rgba.clone()) else {
        return false;
    };
    let (frames, delay_ms): (Vec<RgbaImage>, u64) = match effect {
        Effect::None => return false,
        // `matrix` only exists for the ASCII logo; pictures get the default.
        Effect::Spin | Effect::Matrix => (
            // Half a turn per loop: |cos| squeezes the width to an edge and back.
            placed(&img, 36, |t| ((PI * t).cos().abs().max(0.04), 1.0, 0.0)),
            40,
        ),
        Effect::Pulse => (
            placed(&img, 30, |t| {
                let s = 0.93 + 0.07 * (2.0 * PI * t).cos();
                (s, s, 0.0)
            }),
            40,
        ),
        Effect::Float => (
            placed(&img, 40, |t| (0.9, 0.9, 0.05 * (2.0 * PI * t).sin())),
            50,
        ),
        Effect::Flip => (flip(&img, 48), 35),
        Effect::Glitch => (glitch(&img, 40), 50),
        Effect::Rainbow => (rainbow(&img, 36), 45),
        Effect::Shine => (shine(&img, 30), 35),
    };

    asset.frames = frames
        .into_iter()
        .map(|f| Frame {
            width: f.width(),
            height: f.height(),
            rgba: f.into_raw(),
            delay: Duration::from_millis(delay_ms),
        })
        .collect();
    // The original file no longer represents what we draw.
    asset.raw.clear();
    asset.kind = super::SourceKind::Static;
    true
}

/// Frames where the picture is scaled to (sx, sy) of its size and shifted
/// vertically by `dy` (fraction of the height), on a canvas of the same size.
/// `place` maps the position in the loop (0..1) to `(sx, sy, dy)`.
fn placed(img: &RgbaImage, count: usize, place: impl Fn(f32) -> (f32, f32, f32)) -> Vec<RgbaImage> {
    // Work premultiplied so scaling doesn't drag the (arbitrary) colour of
    // transparent pixels into the edges.
    let mut pre = img.clone();
    premultiply(&mut pre);
    (0..count)
        .map(|i| {
            let (sx, sy, dy) = place(i as f32 / count as f32);
            let mut canvas = scale_onto_canvas(&pre, sx, sy, dy);
            unpremultiply(&mut canvas);
            canvas
        })
        .collect()
}

fn scale_onto_canvas(pre: &RgbaImage, sx: f32, sy: f32, dy: f32) -> RgbaImage {
    let (w, h) = pre.dimensions();
    let fw = ((w as f32 * sx).round() as u32).clamp(1, w);
    let fh = ((h as f32 * sy).round() as u32).clamp(1, h);
    let scaled = if (fw, fh) == (w, h) {
        pre.clone()
    } else {
        image::imageops::resize(pre, fw, fh, FilterType::Triangle)
    };
    let mut canvas = RgbaImage::new(w, h);
    let x = (w - fw) as i64 / 2;
    let y = (h - fh) as i64 / 2 + (h as f32 * dy).round() as i64;
    image::imageops::replace(&mut canvas, &scaled, x, y);
    canvas
}

/// A full turn: the front for the first and last quarter, the back (mirror
/// image, in shadow) in between, both dimming as they turn edge-on.
fn flip(img: &RgbaImage, count: usize) -> Vec<RgbaImage> {
    let mut front = img.clone();
    premultiply(&mut front);
    let back = image::imageops::flip_horizontal(&front);
    (0..count)
        .map(|i| {
            let cos = (2.0 * PI * i as f32 / count as f32).cos();
            let (face, base_light) = if cos >= 0.0 { (&front, 1.0) } else { (&back, 0.6) };
            let light = base_light * (0.7 + 0.3 * cos.abs());
            let mut canvas = scale_onto_canvas(face, cos.abs().max(0.04), 1.0, 0.0);
            for p in canvas.pixels_mut() {
                for c in &mut p.0[..3] {
                    *c = (*c as f32 * light) as u8;
                }
            }
            unpremultiply(&mut canvas);
            canvas
        })
        .collect()
}

/// Mostly the plain picture, with short bursts where horizontal slices jump
/// sideways and the red and blue channels drift apart.
fn glitch(img: &RgbaImage, count: usize) -> Vec<RgbaImage> {
    let (w, h) = img.dimensions();
    let mut rng = Rng(0x9E37_79B9);
    (0..count)
        .map(|i| {
            // Three short bursts per loop; the rest of the time (and on frame
            // 0, which is what a snapshot shows) the picture is clean.
            if !matches!(i, 6..=8 | 19..=20 | 30..=33) {
                return img.clone();
            }
            let max_shift = (w as f32 * 0.08).max(1.0);
            let fringe = (w as f32 * 0.015).max(1.0) as i64;
            let mut out = RgbaImage::new(w, h);
            let mut y = 0;
            while y < h {
                let band = (rng.unit() * h as f32 * 0.12) as u32 + 2;
                let shift = if rng.unit() < 0.45 {
                    ((rng.unit() * 2.0 - 1.0) * max_shift) as i64
                } else {
                    0
                };
                for yy in y..(y + band).min(h) {
                    for x in 0..w as i64 {
                        let get = |dx: i64| {
                            let sx = x - shift + dx;
                            (0..w as i64).contains(&sx).then(|| img.get_pixel(sx as u32, yy).0)
                        };
                        let mid = get(0).unwrap_or([0; 4]);
                        let red = get(fringe).unwrap_or([0; 4]);
                        let blue = get(-fringe).unwrap_or([0; 4]);
                        let alpha = mid[3].max(red[3]).max(blue[3]);
                        let on = |p: [u8; 4], c: usize| if p[3] > 0 { p[c] } else { 0 };
                        out.put_pixel(
                            x as u32,
                            yy,
                            image::Rgba([on(red, 0), on(mid, 1), on(blue, 2), alpha]),
                        );
                    }
                }
                y += band;
            }
            out
        })
        .collect()
}

/// Rotate every pixel's hue one full turn over the loop.
fn rainbow(img: &RgbaImage, count: usize) -> Vec<RgbaImage> {
    (0..count)
        .map(|i| {
            let turn = 360.0 * i as f32 / count as f32;
            let mut out = img.clone();
            for p in out.pixels_mut().filter(|p| p.0[3] > 0) {
                let (h, s, l) = super::accent::rgb_to_hsl(p.0[0], p.0[1], p.0[2]);
                let (r, g, b) = super::accent::hsl_to_rgb((h + turn) % 360.0, s, l);
                p.0[..3].copy_from_slice(&[r, g, b]);
            }
            out
        })
        .collect()
}

/// A slanted band of light crossing the picture from left to right.
fn shine(img: &RgbaImage, count: usize) -> Vec<RgbaImage> {
    let (w, h) = img.dimensions();
    let band = w as f32 * 0.18;
    let slant = 0.5;
    let span = w as f32 + h as f32 * slant;
    (0..count)
        .map(|i| {
            // Frame 0 is the plain picture; the sweep takes the rest.
            if i == 0 {
                return img.clone();
            }
            let centre = -band + (i - 1) as f32 / (count - 2) as f32 * (span + 2.0 * band);
            let mut out = img.clone();
            for (x, y, p) in out.enumerate_pixels_mut().filter(|(_, _, p)| p.0[3] > 0) {
                let d = (x as f32 + y as f32 * slant - centre).abs();
                let glow = (1.0 - d / band).max(0.0) * 0.65;
                if glow > 0.0 {
                    for c in &mut p.0[..3] {
                        *c = (*c as f32 + (255.0 - *c as f32) * glow) as u8;
                    }
                }
            }
            out
        })
        .collect()
}

/// Small deterministic generator: the effects must look the same every run.
pub(crate) struct Rng(pub u32);

impl Rng {
    pub fn next(&mut self) -> u32 {
        // xorshift32
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    /// Uniform in 0..1.
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 8) as f32 / (1u32 << 24) as f32
    }
}

fn premultiply(img: &mut RgbaImage) {
    for p in img.pixels_mut() {
        let a = p.0[3] as u32;
        for c in &mut p.0[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
}

fn unpremultiply(img: &mut RgbaImage) {
    for p in img.pixels_mut() {
        let a = p.0[3] as u32;
        if a > 0 {
            for c in &mut p.0[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::SourceKind;

    /// 20x20: left half red, right half blue, fully opaque.
    fn still() -> ImageAsset {
        let mut rgba = Vec::new();
        for _ in 0..20 {
            for x in 0..20 {
                rgba.extend_from_slice(if x < 10 { &[200, 30, 30, 255] } else { &[30, 30, 200, 255] });
            }
        }
        let frame = Frame { width: 20, height: 20, rgba, delay: Duration::ZERO };
        ImageAsset { kind: SourceKind::Static, frames: vec![frame], raw: vec![1] }
    }

    fn opaque(f: &Frame) -> usize {
        f.rgba.chunks_exact(4).filter(|p| p[3] == 255).count()
    }

    fn px(f: &Frame, x: usize, y: usize) -> [u8; 4] {
        f.rgba[(y * 20 + x) * 4..][..4].try_into().unwrap()
    }

    #[test]
    fn spin_squeezes_to_a_sliver() {
        let mut a = still();
        assert!(apply(&mut a, Effect::Spin));
        assert_eq!(a.frames.len(), 36);
        assert_eq!(opaque(&a.frames[0]), 400);
        let mid = &a.frames[18];
        assert!(opaque(mid) > 0 && opaque(mid) <= 40, "{}", opaque(mid));
    }

    #[test]
    fn flip_shows_a_mirrored_darker_back() {
        let mut a = still();
        assert!(apply(&mut a, Effect::Flip));
        let (front, back) = (&a.frames[0], &a.frames[24]);
        assert_eq!(px(front, 2, 10), [200, 30, 30, 255]);
        // Half a turn later the blue half is on the left, and in shadow.
        let p = px(back, 2, 10);
        assert!(p[2] > p[0] && p[2] < 200, "{p:?}");
    }

    #[test]
    fn every_effect_starts_on_the_plain_picture() {
        for effect in [Effect::Spin, Effect::Flip, Effect::Pulse, Effect::Glitch, Effect::Rainbow, Effect::Shine] {
            let mut a = still();
            let original = a.frames[0].rgba.clone();
            assert!(apply(&mut a, effect), "{effect:?}");
            assert!(a.frames.len() > 1);
            assert_eq!(a.frames[0].rgba, original, "{effect:?}");
            assert!(a.frames.iter().any(|f| f.rgba != original), "{effect:?} never moves");
        }
    }

    #[test]
    fn rainbow_changes_hue_not_shape() {
        let mut a = still();
        apply(&mut a, Effect::Rainbow);
        let third = &a.frames[12];
        assert_eq!(opaque(third), 400);
        // Red rotated by 120 degrees is green.
        let p = px(third, 2, 10);
        assert!(p[1] > p[0] && p[1] > p[2], "{p:?}");
    }

    #[test]
    fn animated_sources_and_none_are_left_alone() {
        let mut a = still();
        assert!(!apply(&mut a, Effect::None));
        a.frames.push(a.frames[0].clone());
        assert!(!apply(&mut a, Effect::Pulse));
        assert_eq!(a.frames.len(), 2);
    }

    #[test]
    fn parses_every_name() {
        assert_eq!(Effect::parse("Flip").unwrap(), Effect::Flip);
        assert_eq!(Effect::parse("matrix").unwrap(), Effect::Matrix);
        assert!(Effect::parse("wobble").is_err());
    }
}
