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
    /// Ripple like a flag; on the ASCII logo, ripples of light.
    Wave,
    /// A hop in place, squashing on the way down. Image logos only.
    Bounce,
    /// ASCII logo only: written out character by character.
    Type,
    /// Turn in the plane, like a wheel.
    Rotate,
    /// Rock from side to side on its base.
    Swing,
    /// Sink into the ground and rise again.
    Rise,
    /// Two quick beats and a rest.
    Heartbeat,
    /// Lean back lazily, stay there a while, straighten up.
    Lean,
    /// The move that suits the built-in logo: Debian's swirl turns, Arch's
    /// peak rises, the penguin rocks... Other pictures spin.
    Signature,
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
                anyhow!(
                    "effect expects none|spin|flip|pulse|float|glitch|rainbow|shine|wave|bounce|rotate|swing|rise|heartbeat|lean|signature|matrix|type"
                )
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
        // `matrix` and `type` only exist for the ASCII logo; pictures get
        // the default.
        Effect::Spin | Effect::Matrix | Effect::Type | Effect::Signature => (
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
        Effect::Wave => (wave(&img, 36), 45),
        Effect::Bounce => (placed(&img, 44, bounce), 30),
        Effect::Rotate => (rotate(&img, 48), 40),
        Effect::Swing => (swing(&img, 44), 40),
        Effect::Lean => (lean(&img, 56), 45),
        Effect::Rise => (
            placed(&img, 44, |t| {
                let ease = |u: f32| u * u * (3.0 - 2.0 * u);
                // Down in a quarter of the loop, up in half, then standing.
                let sy = if t < 0.25 {
                    1.0 - 0.94 * ease(t / 0.25)
                } else if t < 0.75 {
                    0.06 + 0.94 * ease((t - 0.25) / 0.5)
                } else {
                    1.0
                };
                // Anchored to the bottom of the canvas.
                (1.0, sy, (1.0 - sy) / 2.0)
            }),
            35,
        ),
        Effect::Heartbeat => (
            placed(&img, 36, |t| {
                let beat = |at: f32| (-((t - at) / 0.045).powi(2)).exp();
                let s = 0.86 + 0.14 * beat(0.16) + 0.09 * beat(0.36);
                (s, s, 0.0)
            }),
            35,
        ),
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

/// The premultiplied picture turned by `angle` (radians, clockwise) around
/// `pivot` and scaled by `scale` about the same point.
fn turned(pre: &RgbaImage, angle: f32, scale: f32, pivot: (f32, f32)) -> RgbaImage {
    let (w, h) = pre.dimensions();
    let (sin, cos) = angle.sin_cos();
    let mut out = RgbaImage::new(w, h);
    let at = |x: i64, y: i64| -> [f32; 4] {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            return [0.0; 4];
        }
        pre.get_pixel(x as u32, y as u32).0.map(f32::from)
    };
    for y in 0..h {
        for x in 0..w {
            // Where this pixel comes from in the unturned picture.
            let (dx, dy) = (x as f32 + 0.5 - pivot.0, y as f32 + 0.5 - pivot.1);
            let sx = (dx * cos + dy * sin) / scale + pivot.0 - 0.5;
            let sy = (-dx * sin + dy * cos) / scale + pivot.1 - 0.5;
            let (x0, y0) = (sx.floor(), sy.floor());
            let (fx, fy) = (sx - x0, sy - y0);
            let (x0, y0) = (x0 as i64, y0 as i64);
            let (a, b, c, d) = (at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1));
            let mut p = [0u8; 4];
            for i in 0..4 {
                let top = a[i] + (b[i] - a[i]) * fx;
                let bottom = c[i] + (d[i] - c[i]) * fx;
                p[i] = (top + (bottom - top) * fy).round() as u8;
            }
            out.put_pixel(x, y, image::Rgba(p));
        }
    }
    out
}

/// A full turn in the plane, like a wheel. The picture is shrunk just
/// enough that nothing leaves the canvas on the way round.
fn rotate(img: &RgbaImage, count: usize) -> Vec<RgbaImage> {
    let (w, h) = img.dimensions();
    let centre = (w as f32 / 2.0, h as f32 / 2.0);
    let reach = img
        .enumerate_pixels()
        .filter(|(_, _, p)| p.0[3] > 8)
        .map(|(x, y, _)| (x as f32 + 0.5 - centre.0).hypot(y as f32 + 0.5 - centre.1))
        .fold(0.0, f32::max);
    let room = centre.0.min(centre.1) - 1.0;
    let scale = if reach > room { room / reach } else { 1.0 };
    let mut pre = img.clone();
    premultiply(&mut pre);
    (0..count)
        .map(|i| {
            let mut frame = turned(&pre, 2.0 * PI * i as f32 / count as f32, scale, centre);
            unpremultiply(&mut frame);
            frame
        })
        .collect()
}

/// Rocking from side to side on its base, twice, like a penguin's waddle.
fn swing(img: &RgbaImage, count: usize) -> Vec<RgbaImage> {
    let (w, h) = img.dimensions();
    let pivot = (w as f32 / 2.0, h as f32 * 0.98);
    let mut pre = img.clone();
    premultiply(&mut pre);
    (0..count)
        .map(|i| {
            let angle = 8f32.to_radians() * (4.0 * PI * i as f32 / count as f32).sin();
            let mut frame = turned(&pre, angle, 0.82, pivot);
            unpremultiply(&mut frame);
            frame
        })
        .collect()
}

/// Leaning back on its base, unhurried: over, a long rest, and upright again.
fn lean(img: &RgbaImage, count: usize) -> Vec<RgbaImage> {
    let (w, h) = img.dimensions();
    let pivot = (w as f32 / 2.0, h as f32 * 0.98);
    let mut pre = img.clone();
    premultiply(&mut pre);
    let ease = |u: f32| u * u * (3.0 - 2.0 * u);
    (0..count)
        .map(|i| {
            let t = i as f32 / count as f32;
            let over = if t < 0.3 {
                ease(t / 0.3)
            } else if t < 0.7 {
                1.0
            } else {
                ease((1.0 - t) / 0.3)
            };
            let mut frame = turned(&pre, -14f32.to_radians() * over, 0.82, pivot);
            unpremultiply(&mut frame);
            frame
        })
        .collect()
}

/// Where the picture is at moment `t` (0..1) of a hop in place: crouch,
/// jump, land with a squash, a smaller second hop, settle. Scaled down so
/// the jump has headroom, and standing on the bottom of the canvas.
fn bounce(t: f32) -> (f32, f32, f32) {
    const SIZE: f32 = 0.8;
    // An arc of `height` over the interval, 0 outside it.
    let arc = |from: f32, to: f32, height: f32| {
        let u = (t - from) / (to - from);
        if (0.0..=1.0).contains(&u) { height * 4.0 * u * (1.0 - u) } else { 0.0 }
    };
    // How squashed it is around a moment on the ground.
    let squash = |at: f32, depth: f32| depth * (-((t - at) / 0.035).powi(2)).exp();
    let lift = arc(0.12, 0.56, 0.2) + arc(0.62, 0.82, 0.05);
    let flat = squash(0.08, 0.10) + squash(0.59, 0.16) + squash(0.84, 0.05);
    let (sx, sy) = (SIZE * (1.0 + flat * 0.6), SIZE * (1.0 - flat));
    // Feet on the floor: centre it, drop it to the bottom, then lift.
    (sx.min(1.0), sy, (1.0 - sy) / 2.0 - lift)
}

/// The picture rippling like a flag in the wind: columns ride a travelling
/// wave, lit on the slopes facing the light.
fn wave(img: &RgbaImage, count: usize) -> Vec<RgbaImage> {
    let (w, h) = img.dimensions();
    // Shrunk a little so the crests stay inside the canvas.
    let mut pre = img.clone();
    premultiply(&mut pre);
    let mut base = scale_onto_canvas(&pre, 0.9, 0.9, 0.0);
    unpremultiply(&mut base);
    let amplitude = h as f32 * 0.035;
    (0..count)
        .map(|i| {
            let phase = 2.0 * PI * i as f32 / count as f32;
            let mut out = RgbaImage::new(w, h);
            for x in 0..w {
                let angle = 2.0 * PI * 1.4 * x as f32 / w as f32 - phase;
                let dy = (amplitude * angle.sin()).round() as i64;
                let light = 1.0 + 0.16 * angle.cos();
                for y in 0..h as i64 {
                    let from = y - dy;
                    if !(0..h as i64).contains(&from) {
                        continue;
                    }
                    let mut p = *base.get_pixel(x, from as u32);
                    for c in &mut p.0[..3] {
                        *c = (*c as f32 * light).min(255.0) as u8;
                    }
                    out.put_pixel(x, y as u32, p);
                }
            }
            out
        })
        .collect()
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

/// Things that fall or rise across the picture, on top of whatever it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Particles {
    Snow,
    Rain,
    Sparks,
}

impl Particles {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "snow" => Ok(Particles::Snow),
            "rain" => Ok(Particles::Rain),
            "sparks" => Ok(Particles::Sparks),
            _ => Err(anyhow!("particles expects snow|rain|sparks")),
        }
    }
}

/// Draw `kind` over every frame. A still picture becomes a two-second loop
/// first. Every particle completes a whole number of trips per loop, so the
/// animation repeats without a jump.
pub fn particles(asset: &mut ImageAsset, kind: Particles) {
    if asset.frames.len() == 1 {
        let mut frame = asset.frames[0].clone();
        frame.delay = Duration::from_millis(50);
        asset.frames = vec![frame; 40];
    }
    struct Particle {
        x: f32,
        y: f32,
        trips: f32,
        size: f32,
        phase: f32,
    }
    let (count, seed) = match kind {
        Particles::Snow => (46, 0x5eed_0001),
        Particles::Rain => (38, 0x5eed_0002),
        Particles::Sparks => (44, 0x5eed_0003),
    };
    let mut rng = Rng(seed);
    let swarm: Vec<Particle> = (0..count)
        .map(|i| Particle {
            x: rng.unit(),
            y: rng.unit(),
            trips: match kind {
                // A slow near layer and a few quicker flakes.
                Particles::Snow => 1.0 + (i % 4 == 0) as u8 as f32,
                Particles::Rain => 3.0 + (i % 3) as f32,
                Particles::Sparks => 1.0 + (i % 2) as f32,
            },
            size: 0.5 + rng.unit(),
            phase: rng.unit() * 2.0 * PI,
        })
        .collect();

    let total = asset.frames.len();
    for (i, frame) in asset.frames.iter_mut().enumerate() {
        let t = i as f32 / total as f32;
        let (w, h) = (frame.width as f32, frame.height as f32);
        let Some(mut img) = RgbaImage::from_raw(frame.width, frame.height, std::mem::take(&mut frame.rgba))
        else {
            continue;
        };
        for p in &swarm {
            let travelled = (p.y + p.trips * t).fract();
            match kind {
                Particles::Snow => {
                    let x = p.x + 0.025 * (2.0 * PI * t + p.phase).sin();
                    dot(&mut img, x * w, travelled * h, w * 0.011 * p.size, [255, 255, 255], 0.92);
                }
                Particles::Rain => {
                    // A short slanted streak: a few dots in a row.
                    let len = h * 0.07 * p.size;
                    for step in 0..16 {
                        let back = step as f32 / 15.0 * len;
                        dot(
                            &mut img,
                            p.x * w + back * 0.25,
                            travelled * h - back,
                            w * 0.0035,
                            [190, 216, 255],
                            0.8 * (1.0 - step as f32 / 16.0),
                        );
                    }
                }
                Particles::Sparks => {
                    // Rise from the bottom, cooling and fading on the way.
                    let up = travelled;
                    let x = p.x + 0.04 * (2.0 * PI * (t * 2.0) + p.phase).sin() * up;
                    let colour = [255, (225.0 - 120.0 * up) as u8, (120.0 - 110.0 * up).max(0.0) as u8];
                    dot(&mut img, x * w, (1.0 - up) * h, w * 0.011 * p.size, colour, (1.0 - up).powf(0.45));
                }
            }
        }
        frame.rgba = img.into_raw();
    }
}

/// A soft disc blended over the picture, transparent parts included.
fn dot(img: &mut RgbaImage, cx: f32, cy: f32, radius: f32, colour: [u8; 3], strength: f32) {
    let radius = radius.max(0.8);
    let (w, h) = (img.width() as i32, img.height() as i32);
    let reach = radius.ceil() as i32 + 1;
    for y in (cy as i32 - reach).max(0)..=(cy as i32 + reach).min(h - 1) {
        for x in (cx as i32 - reach).max(0)..=(cx as i32 + reach).min(w - 1) {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let a = (radius + 0.5 - d).clamp(0.0, 1.0) * strength;
            if a <= 0.0 {
                continue;
            }
            let p = img.get_pixel_mut(x as u32, y as u32);
            let under = p.0[3] as f32 / 255.0;
            let alpha = a + under * (1.0 - a);
            for c in 0..3 {
                let mixed = colour[c] as f32 * a + p.0[c] as f32 * under * (1.0 - a);
                p.0[c] = (mixed / alpha).round().clamp(0.0, 255.0) as u8;
            }
            p.0[3] = (alpha * 255.0).round() as u8;
        }
    }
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
    fn new_moves_start_from_rest_and_stay_on_the_canvas() {
        // An off-centre block, so every move changes the picture.
        let mut img = RgbaImage::new(40, 40);
        for y in 6..30 {
            for x in 4..36 {
                img.put_pixel(x, y, image::Rgba([200, 60, 20, 255]));
            }
        }
        let ink = |f: &RgbaImage| f.pixels().filter(|p| p.0[3] > 128).count();
        for effect in [Effect::Rotate, Effect::Swing, Effect::Rise, Effect::Heartbeat, Effect::Lean] {
            let mut asset = ImageAsset {
                kind: super::super::SourceKind::Static,
                frames: vec![Frame { width: 40, height: 40, rgba: img.clone().into_raw(), delay: Duration::ZERO }],
                raw: Vec::new(),
            };
            assert!(apply(&mut asset, effect));
            assert!(asset.frames.len() > 20, "{effect:?}");
            let frames: Vec<RgbaImage> = asset
                .frames
                .iter()
                .map(|f| RgbaImage::from_raw(f.width, f.height, f.rgba.clone()).unwrap())
                .collect();
            assert!(frames.iter().all(|f| f.dimensions() == (40, 40) && ink(f) > 0), "{effect:?}");
            assert!(frames.iter().any(|f| f != &frames[0]), "{effect:?} does not move");
        }
    }

    #[test]
    fn rotating_keeps_the_whole_picture_in_view() {
        let mut img = RgbaImage::new(40, 40);
        for p in img.pixels_mut() {
            *p = image::Rgba([10, 200, 90, 255]);
        }
        // A full square has corners that would leave the canvas: it is
        // shrunk, so the turned frames keep (roughly) the same amount of ink.
        let frames = rotate(&img, 8);
        let ink = |f: &RgbaImage| f.pixels().map(|p| p.0[3] as u32).sum::<u32>() as f32;
        let (upright, diagonal) = (ink(&frames[0]), ink(&frames[1]));
        assert!((upright - diagonal).abs() / upright < 0.06, "{upright} vs {diagonal}");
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
