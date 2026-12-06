//! Built-in image logos. Most are a brand-coloured disc ("coin") with the
//! distro mark in white, rendered at runtime from a small bundled alpha mask;
//! a few are ready-made full-colour pictures. They give `--effect` something
//! to animate when the user has no image of their own.
//!
//! The pictures in `assets/emblems/` are derived from the font-logos project
//! (https://github.com/lukas-w/font-logos, Unlicense); see THIRD-PARTY-LICENSES.

use std::time::Duration;

use image::imageops::FilterType;

use crate::image::Frame;

/// Side of the rendered square, in pixels.
const SIZE: u32 = 320;
/// Fraction of the coin's width taken by the mark.
const MARK_SCALE: f32 = 0.58;

struct Emblem {
    name: &'static str,
    /// Coin colour; `None` when the PNG is a finished RGBA picture to show
    /// as it is rather than a mask for the mark.
    color: Option<[u8; 3]>,
    png: &'static [u8],
}

macro_rules! emblem {
    ($name:literal, $r:literal, $g:literal, $b:literal) => {
        Emblem {
            name: $name,
            color: Some([$r, $g, $b]),
            png: include_bytes!(concat!("../../assets/emblems/", $name, ".png")),
        }
    };
    ($name:literal) => {
        Emblem {
            name: $name,
            color: None,
            png: include_bytes!(concat!("../../assets/emblems/", $name, ".png")),
        }
    };
}

/// Names match [`super::Logo::name`], so anything `--logo` resolves works here.
static EMBLEMS: &[Emblem] = &[
    emblem!("arch", 23, 147, 209),
    emblem!("ubuntu", 233, 84, 32),
    emblem!("debian", 215, 10, 83),
    emblem!("fedora", 81, 162, 218),
    emblem!("mint", 134, 190, 67),
    emblem!("pop", 72, 185, 199),
    emblem!("manjaro", 53, 191, 92),
    emblem!("opensuse", 115, 186, 37),
    emblem!("alpine", 13, 89, 127),
    emblem!("nixos", 82, 119, 195),
    emblem!("endeavouros", 127, 63, 191),
    emblem!("artix", 16, 160, 204),
    emblem!("gentoo", 84, 72, 122),
    emblem!("void", 71, 128, 97),
    emblem!("kali", 54, 123, 240),
    emblem!("macos"),
    emblem!("windows", 0, 120, 212),
    emblem!("tux", 60, 60, 66),
];

/// Render the image logo for `name`, or `None` if there is no emblem for it.
pub fn render(name: &str) -> Option<Frame> {
    let emblem = EMBLEMS.iter().find(|e| e.name == name)?;
    let decoded = image::load_from_memory(emblem.png).ok()?;
    let delay = Duration::from_millis(100);
    let Some([r, g, b]) = emblem.color else {
        let art = decoded.to_rgba8();
        let (width, height) = art.dimensions();
        return Some(Frame { width, height, rgba: art.into_raw(), delay });
    };
    let mask = decoded.to_luma8();
    let mark_px = (SIZE as f32 * MARK_SCALE) as u32;
    let mask = image::imageops::resize(&mask, mark_px, mark_px, FilterType::Triangle);
    let offset = (SIZE - mark_px) / 2;

    let centre = SIZE as f32 / 2.0;
    let radius = centre - 1.0;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (dx, dy) = (x as f32 + 0.5 - centre, y as f32 + 0.5 - centre);
            // Antialiased disc edge.
            let alpha = (radius - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            let in_mark = (offset..offset + mark_px).contains(&x)
                && (offset..offset + mark_px).contains(&y);
            let m = if in_mark {
                mask.get_pixel(x - offset, y - offset).0[0] as f32 / 255.0
            } else {
                0.0
            };
            let mix = |c: u8| (c as f32 + (255.0 - c as f32) * m).round() as u8;
            // Outside the disc the pixel keeps the coin colour (at alpha 0) so
            // later resizes don't bleed a dark fringe into the edge.
            rgba.extend_from_slice(&[mix(r), mix(g), mix(b), (alpha * 255.0).round() as u8]);
        }
    }
    Some(Frame { width: SIZE, height: SIZE, rgba, delay })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ascii_logo_has_an_emblem() {
        for logo in crate::logo::ALL {
            let f = render(logo.name).unwrap_or_else(|| panic!("no emblem for {}", logo.name));
            assert_eq!(f.rgba.len(), (f.width * f.height * 4) as usize);
            // Transparent corner, and something opaque to look at.
            assert_eq!(f.rgba[3], 0);
            assert!(f.rgba.chunks_exact(4).filter(|p| p[3] == 255).count() > 1000);
        }
    }
}
