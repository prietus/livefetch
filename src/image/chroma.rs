use anyhow::{anyhow, Result};

use super::loader::{Frame, ImageAsset};

#[derive(Clone, Copy, Debug)]
pub enum ChromaKey {
    None,
    Auto,
    Color(u8, u8, u8),
}

impl ChromaKey {
    pub fn parse(s: &str) -> Result<Self> {
        let s = s.trim().to_ascii_lowercase();
        Ok(match s.as_str() {
            "none" | "" => ChromaKey::None,
            "auto" => ChromaKey::Auto,
            "white" => ChromaKey::Color(255, 255, 255),
            "black" => ChromaKey::Color(0, 0, 0),
            other => {
                let hex = other.trim_start_matches('#');
                if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(anyhow!("expected none, auto, white, black or #RRGGBB"));
                }
                let r = u8::from_str_radix(&hex[0..2], 16)?;
                let g = u8::from_str_radix(&hex[2..4], 16)?;
                let b = u8::from_str_radix(&hex[4..6], 16)?;
                ChromaKey::Color(r, g, b)
            }
        })
    }
}

/// Which pixels matching the chroma colour are removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum ChromaFill {
    /// Only the area connected to the image borders (keeps same-coloured
    /// details inside the subject, e.g. a white logo on a white background).
    Edges,
    /// Every matching pixel, anywhere in the image.
    All,
}

impl ChromaFill {
    pub fn parse(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "edges" => Ok(ChromaFill::Edges),
            "all" => Ok(ChromaFill::All),
            _ => Err(anyhow!("chroma fill expects edges|all")),
        }
    }
}

type Rgb = (u8, u8, u8);

/// Mutates the asset in place: background pixels matching the chroma colour
/// (within tolerance) get alpha=0 and the antialiased rim left around the
/// subject is cleaned up. Returns true if any frame was modified.
pub fn apply(asset: &mut ImageAsset, key: ChromaKey, fill: ChromaFill, tol: u8) -> bool {
    let color = match key {
        ChromaKey::None => return false,
        ChromaKey::Color(r, g, b) => (r, g, b),
        ChromaKey::Auto => match detect_background(&asset.frames[0]) {
            Some(c) => c,
            None => return false,
        },
    };
    let mut touched = false;
    for frame in &mut asset.frames {
        touched |= apply_frame(frame, color, fill, tol);
    }
    touched
}

fn apply_frame(frame: &mut Frame, key: Rgb, fill: ChromaFill, tol: u8) -> bool {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let matches = |px: &[u8]| px[3] < 128 || dist(px, key) <= tol as i32;

    // 1. Background mask.
    let mut bg = vec![false; w * h];
    match fill {
        ChromaFill::All => {
            for (i, px) in frame.rgba.chunks_exact(4).enumerate() {
                bg[i] = matches(px);
            }
        }
        ChromaFill::Edges => {
            // Flood fill inwards from every border pixel.
            let mut stack: Vec<usize> = (0..w)
                .flat_map(|x| [x, (h - 1) * w + x])
                .chain((0..h).flat_map(|y| [y * w, y * w + w - 1]))
                .collect();
            while let Some(i) = stack.pop() {
                if bg[i] || !matches(&frame.rgba[i * 4..i * 4 + 4]) {
                    continue;
                }
                bg[i] = true;
                let (x, y) = (i % w, i / w);
                if x > 0 {
                    stack.push(i - 1);
                }
                if x + 1 < w {
                    stack.push(i + 1);
                }
                if y > 0 {
                    stack.push(i - w);
                }
                if y + 1 < h {
                    stack.push(i + w);
                }
            }
        }
    }
    if !bg.contains(&true) {
        return false;
    }

    // 2. Rim cleanup. Pixels on the subject's outline are a blend of subject
    //    and background (antialiasing), which shows up as a halo once the
    //    background is gone. For each one, take the nearby subject pixel that
    //    differs most from the key as the "true" colour, work out how much of
    //    it the blend contains, and turn that into alpha. Two passes, because
    //    the blend can be two pixels wide.
    let original = frame.rgba.clone();
    let mut cleared = bg.clone();
    for _ in 0..2 {
        let mut next = cleared.clone();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if cleared[i] || !window(x, y, w, h, 1).any(|j| cleared[j]) {
                    continue;
                }
                let px = &original[i * 4..i * 4 + 4];
                let Some((solid, solid_dist)) = window(x, y, w, h, 2)
                    .filter(|&j| !bg[j])
                    .map(|j| (j, dist(&original[j * 4..j * 4 + 4], key)))
                    .max_by_key(|&(_, d)| d)
                else {
                    continue;
                };
                // Subject too close to the key colour to tell a blend apart.
                if solid_dist <= 2 * tol as i32 + 8 {
                    continue;
                }
                let coverage = dist(px, key) as f32 / solid_dist as f32;
                if coverage >= 0.95 {
                    continue;
                }
                let out = &mut frame.rgba[i * 4..i * 4 + 4];
                out[..3].copy_from_slice(&original[solid * 4..solid * 4 + 3]);
                out[3] = (coverage * px[3] as f32).round() as u8;
                next[i] = out[3] < 128;
            }
        }
        cleared = next;
    }

    for (i, _) in bg.iter().enumerate().filter(|(_, &b)| b) {
        frame.rgba[i * 4 + 3] = 0;
    }
    true
}

/// Largest per-channel difference between a pixel and the key colour.
fn dist(px: &[u8], (r, g, b): Rgb) -> i32 {
    let d = |a: u8, b: u8| (a as i32 - b as i32).abs();
    d(px[0], r).max(d(px[1], g)).max(d(px[2], b))
}

/// Indices of the pixels within `radius` of (x, y), clipped to the image.
fn window(x: usize, y: usize, w: usize, h: usize, radius: usize) -> impl Iterator<Item = usize> {
    let xs = x.saturating_sub(radius)..=(x + radius).min(w - 1);
    let ys = y.saturating_sub(radius)..=(y + radius).min(h - 1);
    ys.flat_map(move |yy| xs.clone().map(move |xx| yy * w + xx))
}

/// Sample the four corners of the first frame; if a single color dominates,
/// it's the background.
fn detect_background(frame: &Frame) -> Option<Rgb> {
    let w = frame.width as usize;
    let h = frame.height as usize;
    if w < 4 || h < 4 {
        return None;
    }
    let sample = 4usize.min(w.min(h));
    let mut votes: Vec<((u8, u8, u8), u32)> = Vec::new();

    let mut record = |r: u8, g: u8, b: u8, a: u8| {
        if a < 128 {
            return;
        }
        let bucket = (r & 0xF8, g & 0xF8, b & 0xF8);
        if let Some(entry) = votes.iter_mut().find(|(c, _)| *c == bucket) {
            entry.1 += 1;
        } else {
            votes.push((bucket, 1));
        }
    };

    for (cx, cy) in [(0usize, 0usize), (w - sample, 0), (0, h - sample), (w - sample, h - sample)] {
        for dy in 0..sample {
            for dx in 0..sample {
                let idx = ((cy + dy) * w + (cx + dx)) * 4;
                let s = &frame.rgba[idx..idx + 4];
                record(s[0], s[1], s[2], s[3]);
            }
        }
    }
    let total_samples = (sample * sample * 4) as u32;
    let (color, count) = votes.into_iter().max_by_key(|(_, n)| *n)?;
    // Require a dominant color (>60% of opaque corner samples).
    if count * 100 < total_samples * 60 {
        return None;
    }
    Some(color)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const WHITE: [u8; 4] = [255, 255, 255, 255];
    const BLUE: [u8; 4] = [20, 140, 210, 255];

    /// 9x9 white canvas, blue 5x5 square in the middle with a white centre
    /// pixel and one half-blended pixel on its left edge.
    fn frame() -> Frame {
        let mut rgba = Vec::new();
        for y in 0..9 {
            for x in 0..9 {
                let inside = (2..7).contains(&x) && (2..7).contains(&y);
                let px = match (x, y) {
                    (4, 4) => WHITE,
                    (2, 4) => [138, 198, 233, 255],
                    _ if inside => BLUE,
                    _ => WHITE,
                };
                rgba.extend_from_slice(&px);
            }
        }
        Frame { width: 9, height: 9, rgba, delay: Duration::ZERO }
    }

    fn px(f: &Frame, x: usize, y: usize) -> [u8; 4] {
        f.rgba[(y * 9 + x) * 4..][..4].try_into().unwrap()
    }

    #[test]
    fn edges_keeps_enclosed_colour() {
        let mut f = frame();
        assert!(apply_frame(&mut f, (255, 255, 255), ChromaFill::Edges, 24));
        assert_eq!(px(&f, 0, 0)[3], 0);
        assert_eq!(px(&f, 4, 4), WHITE);
        assert_eq!(px(&f, 3, 3), BLUE);
    }

    #[test]
    fn all_removes_enclosed_colour() {
        let mut f = frame();
        apply_frame(&mut f, (255, 255, 255), ChromaFill::All, 24);
        assert_eq!(px(&f, 4, 4)[3], 0);
    }

    #[test]
    fn rim_blend_becomes_alpha() {
        let mut f = frame();
        apply_frame(&mut f, (255, 255, 255), ChromaFill::Edges, 24);
        let p = px(&f, 2, 4);
        assert_eq!(&p[..3], &BLUE[..3]);
        assert!((120..=135).contains(&p[3]), "alpha {}", p[3]);
    }
}
