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
    /// Flip around the vertical axis, like a spinning coin.
    Spin,
    /// Gently grow and shrink.
    Pulse,
    /// Bob up and down.
    Float,
}

impl Effect {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" => Ok(Effect::None),
            "spin" => Ok(Effect::Spin),
            "pulse" => Ok(Effect::Pulse),
            "float" => Ok(Effect::Float),
            _ => Err(anyhow!("effect expects none|spin|pulse|float")),
        }
    }
}

/// Replace a still image with the frames of `effect`. Images that are already
/// animated are left alone. Returns true if the asset was changed.
pub fn apply(asset: &mut ImageAsset, effect: Effect) -> bool {
    if asset.frames.len() != 1 || effect == Effect::None {
        return false;
    }
    let src = &asset.frames[0];
    let Some(mut img) = RgbaImage::from_raw(src.width, src.height, src.rgba.clone()) else {
        return false;
    };
    // Work premultiplied so scaling doesn't drag the (arbitrary) colour of
    // transparent pixels into the edges.
    premultiply(&mut img);
    let (w, h) = (src.width as f32, src.height as f32);

    // Each frame is the source scaled to (sx, sy) of its size and shifted
    // vertically by `dy` (fraction of the height), on a canvas of the same size.
    let (count, delay_ms, place): (usize, u64, Box<dyn Fn(f32) -> (f32, f32, f32)>) = match effect
    {
        // Half a turn per loop: |cos| squeezes the width to an edge and back.
        Effect::Spin => (36, 40, Box::new(|t| ((PI * t).cos().abs().max(0.04), 1.0, 0.0))),
        Effect::Pulse => (30, 40, Box::new(|t| {
            let s = 0.93 + 0.07 * (2.0 * PI * t).cos();
            (s, s, 0.0)
        })),
        Effect::Float => (40, 50, Box::new(|t| (0.9, 0.9, 0.05 * (2.0 * PI * t).sin()))),
        Effect::None => return false,
    };

    let frames = (0..count)
        .map(|i| {
            let (sx, sy, dy) = place(i as f32 / count as f32);
            let fw = ((w * sx).round() as u32).clamp(1, src.width);
            let fh = ((h * sy).round() as u32).clamp(1, src.height);
            let scaled = if (fw, fh) == (src.width, src.height) {
                img.clone()
            } else {
                image::imageops::resize(&img, fw, fh, FilterType::Triangle)
            };
            let mut canvas = RgbaImage::new(src.width, src.height);
            let x = (src.width - fw) as i64 / 2;
            let y = (src.height - fh) as i64 / 2 + (h * dy).round() as i64;
            image::imageops::replace(&mut canvas, &scaled, x, y);
            unpremultiply(&mut canvas);
            Frame {
                width: src.width,
                height: src.height,
                rgba: canvas.into_raw(),
                delay: Duration::from_millis(delay_ms),
            }
        })
        .collect();

    asset.frames = frames;
    // The original file no longer represents what we draw.
    asset.raw.clear();
    asset.kind = super::SourceKind::Static;
    true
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

    fn still() -> ImageAsset {
        let frame = Frame {
            width: 20,
            height: 20,
            rgba: [200, 30, 30, 255].repeat(400),
            delay: Duration::ZERO,
        };
        ImageAsset { kind: SourceKind::Static, frames: vec![frame], raw: vec![1] }
    }

    fn opaque(f: &Frame) -> usize {
        f.rgba.chunks_exact(4).filter(|p| p[3] == 255).count()
    }

    #[test]
    fn spin_squeezes_and_keeps_colour() {
        let mut a = still();
        assert!(apply(&mut a, Effect::Spin));
        assert_eq!(a.frames.len(), 36);
        assert_eq!(opaque(&a.frames[0]), 400);
        // Edge-on in the middle of the loop: a thin opaque sliver.
        let mid = &a.frames[18];
        assert!(opaque(mid) > 0 && opaque(mid) <= 40, "{}", opaque(mid));
        assert!(mid.rgba.chunks_exact(4).all(|p| p[3] == 0 || p[..3] == [200, 30, 30]));
    }

    #[test]
    fn animated_sources_are_left_alone() {
        let mut a = still();
        a.frames.push(a.frames[0].clone());
        assert!(!apply(&mut a, Effect::Pulse));
        assert_eq!(a.frames.len(), 2);
    }
}
