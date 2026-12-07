use anyhow::{anyhow, Result};

use super::loader::Frame;

/// Colour used for the title and the field labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    /// Dominant colour of the logo image; the default cyan when there is no
    /// image or it has no colour to speak of (greyscale).
    Auto,
    /// The classic bold cyan.
    Default,
    Color(u8, u8, u8),
}

impl Accent {
    pub fn parse(s: &str) -> Result<Self> {
        let s = s.trim().to_ascii_lowercase();
        Ok(match s.as_str() {
            "auto" => Accent::Auto,
            "none" | "default" => Accent::Default,
            other => {
                let hex = other.trim_start_matches('#');
                if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(anyhow!("expected auto, none or #RRGGBB"));
                }
                let n = u32::from_str_radix(hex, 16)?;
                Accent::Color((n >> 16) as u8, (n >> 8) as u8, n as u8)
            }
        })
    }
}

/// The most prominent *colourful* tone of a frame: pixels are grouped by hue
/// and each one votes with its saturation, so a big white or black area never
/// wins over the actual brand colour. `None` for greyscale / empty images.
pub fn dominant(frame: &Frame) -> Option<(u8, u8, u8)> {
    const BUCKETS: usize = 24;
    // Per hue bucket: total weight and weighted RGB sum.
    let mut acc = [(0f64, [0f64; 3]); BUCKETS];
    let mut opaque = 0usize;
    for px in frame.rgba.chunks_exact(4).filter(|p| p[3] >= 128) {
        opaque += 1;
        let (h, s, l) = rgb_to_hsl(px[0], px[1], px[2]);
        if s < 0.2 || !(0.1..=0.9).contains(&l) {
            continue;
        }
        let weight = s as f64;
        let b = &mut acc[((h / 360.0 * BUCKETS as f32) as usize).min(BUCKETS - 1)];
        b.0 += weight;
        for c in 0..3 {
            b.1[c] += px[c] as f64 * weight;
        }
    }
    let (weight, sum) = acc
        .iter()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .copied()?;
    // Ignore stray coloured specks (antialiasing, compression noise).
    if weight <= opaque as f64 * 0.01 {
        return None;
    }
    Some((
        (sum[0] / weight) as u8,
        (sum[1] / weight) as u8,
        (sum[2] / weight) as u8,
    ))
}

/// Pull the lightness into a band that stays legible as text on both dark and
/// light terminal backgrounds, keeping hue and saturation.
pub fn legible((r, g, b): (u8, u8, u8)) -> (u8, u8, u8) {
    let (h, s, l) = rgb_to_hsl(r, g, b);
    hsl_to_rgb(h, s, l.clamp(0.45, 0.65))
}

pub(crate) fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s.min(1.0), l)
}

pub(crate) fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (u8, u8, u8) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h / 60.0;
    let x = c * (1.0 - (hp.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let to8 = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    (to8(r), to8(g), to8(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn frame(pixels: &[[u8; 4]]) -> Frame {
        Frame {
            width: pixels.len() as u32,
            height: 1,
            rgba: pixels.concat(),
            delay: Duration::ZERO,
        }
    }

    #[test]
    fn colour_beats_larger_white_area() {
        let mut px = vec![[255, 255, 255, 255]; 70];
        px.extend(vec![[215, 10, 83, 255]; 30]);
        let (r, g, b) = dominant(&frame(&px)).unwrap();
        assert!(r > 200 && g < 30 && b > 60 && b < 100, "{r},{g},{b}");
    }

    #[test]
    fn greyscale_and_transparent_have_no_accent() {
        assert_eq!(dominant(&frame(&[[90, 90, 90, 255]; 10])), None);
        assert_eq!(dominant(&frame(&[[255, 0, 0, 0]; 10])), None);
    }

    #[test]
    fn legible_lifts_dark_colours_and_keeps_hue() {
        let (r, g, b) = legible((0, 0, 60));
        assert!(b > 150 && r < b && g < b, "{r},{g},{b}");
        assert_eq!(legible((81, 162, 218)), (81, 162, 218));
    }

    #[test]
    fn parses() {
        assert_eq!(Accent::parse("#D70A53").unwrap(), Accent::Color(215, 10, 83));
        assert_eq!(Accent::parse("auto").unwrap(), Accent::Auto);
        assert!(Accent::parse("red").is_err());
    }
}
