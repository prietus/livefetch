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

/// Looked up by logo name (see [`super::candidates`]).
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
    emblem!("slackware", 70, 90, 170),
    // Distros without ASCII art of their own (the penguin stands in there).
    emblem!("almalinux", 15, 66, 102),
    emblem!("archcraft", 98, 174, 122),
    emblem!("arcolinux", 108, 160, 220),
    emblem!("centos", 150, 60, 140),
    emblem!("crystal", 164, 84, 249),
    emblem!("deepin", 0, 124, 255),
    emblem!("devuan", 71, 82, 99),
    emblem!("elementary", 100, 186, 255),
    emblem!("freebsd", 171, 43, 40),
    emblem!("garuda", 139, 92, 246),
    emblem!("guix", 240, 170, 20),
    emblem!("kubuntu", 0, 121, 193),
    emblem!("mageia", 38, 125, 186),
    emblem!("mx", 56, 60, 66),
    emblem!("neon", 39, 174, 150),
    emblem!("openbsd", 222, 170, 20),
    emblem!("parrot", 21, 180, 200),
    emblem!("puppy", 70, 110, 160),
    emblem!("qubes", 62, 137, 236),
    emblem!("raspbian", 197, 26, 74),
    emblem!("rhel", 220, 20, 20),
    emblem!("rocky", 16, 185, 129),
    emblem!("solus", 82, 148, 226),
    emblem!("tails", 86, 52, 125),
    emblem!("trisquel", 0, 86, 160),
    emblem!("xerolinux", 136, 81, 213),
    emblem!("zorin", 21, 166, 240),
];

/// Names of every built-in image logo.
pub fn names() -> impl Iterator<Item = &'static str> {
    EMBLEMS.iter().map(|e| e.name)
}

/// The plate the distro mark sits on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum LogoShape {
    /// A disc, like a coin (the default)
    #[default]
    Circle,
    /// A square with generously rounded corners, like an app icon
    Squircle,
    /// A hexagon standing on a point
    Hexagon,
    /// A shield: flat on top, pointed below
    Shield,
    /// Only the rim of the disc, the mark in the distro's colour inside
    Ring,
    /// No plate: just the mark, in the distro's colour, moving the way
    /// that suits it
    None,
}

impl LogoShape {
    pub fn parse(s: &str) -> anyhow::Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "circle" => Ok(LogoShape::Circle),
            "squircle" => Ok(LogoShape::Squircle),
            "hexagon" => Ok(LogoShape::Hexagon),
            "shield" => Ok(LogoShape::Shield),
            "ring" => Ok(LogoShape::Ring),
            "none" => Ok(LogoShape::None),
            _ => Err(anyhow::anyhow!("logo_shape expects circle|squircle|hexagon|shield|ring|none")),
        }
    }

    /// The effect that suits the shape when none is asked for: discs spin
    /// like coins, the others move in ways that show their outline.
    pub fn default_effect(self) -> crate::image::Effect {
        use crate::image::Effect;
        match self {
            LogoShape::Circle | LogoShape::Hexagon | LogoShape::Ring => Effect::Spin,
            LogoShape::Squircle => Effect::Flip,
            LogoShape::Shield => Effect::Shine,
            LogoShape::None => Effect::Wave,
        }
    }

    /// The effect for the logo `name` on this plate when none is asked
    /// for: the bare mark moves the way that suits it.
    pub fn effect_for(self, name: &str) -> crate::image::Effect {
        match self {
            LogoShape::None => signature(name),
            _ => self.default_effect(),
        }
    }

    /// Fraction of the canvas taken by the mark, and how far its centre is
    /// moved down (fraction of the canvas; negative is up).
    fn mark(self) -> (f32, f32) {
        match self {
            LogoShape::Circle => (MARK_SCALE, 0.0),
            LogoShape::Squircle => (0.64, 0.0),
            LogoShape::Hexagon => (0.54, 0.0),
            LogoShape::Shield => (0.52, -0.05),
            LogoShape::Ring => (0.56, 0.0),
            LogoShape::None => (0.94, 0.0),
        }
    }

    /// Signed distance from the plate's edge, in units of half the canvas:
    /// negative inside. `(x, y)` runs from -1 to 1, `y` downwards.
    fn distance(self, x: f32, y: f32) -> f32 {
        let (ax, ay) = (x.abs(), y.abs());
        match self {
            LogoShape::Circle | LogoShape::Ring => (x * x + y * y).sqrt() - 1.0,
            LogoShape::Squircle => {
                const HALF: f32 = 0.94;
                const CORNER: f32 = 0.42;
                let (qx, qy) = (ax - (HALF - CORNER), ay - (HALF - CORNER));
                (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - CORNER
            }
            LogoShape::Hexagon => {
                // A regular hexagon with points up and down, corners eased.
                const APOTHEM: f32 = 0.78;
                const ROUND: f32 = 0.08;
                const K: (f32, f32, f32) = (-0.866_025_4, 0.5, 0.577_350_3);
                // The textbook form has its points left and right: turn it.
                let (mut px, mut py) = (ay, ax);
                let dot = (K.0 * px + K.1 * py).min(0.0);
                px -= 2.0 * dot * K.0;
                py -= 2.0 * dot * K.1;
                px -= px.clamp(-K.2 * APOTHEM, K.2 * APOTHEM);
                py -= APOTHEM;
                (px * px + py * py).sqrt() * py.signum() - ROUND
            }
            LogoShape::Shield => {
                const TOP: f32 = -0.9;
                const SHOULDER: f32 = 0.05;
                const TIP: f32 = 0.97;
                const HALF: f32 = 0.8;
                const ROUND: f32 = 0.1;
                if y <= SHOULDER {
                    // The upper part is a box with slightly eased corners.
                    let (qx, qy) = (ax - (HALF - ROUND), (TOP + ROUND) - y);
                    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - ROUND
                } else {
                    // Below, the sides curve in to a point.
                    let t = ((y - SHOULDER) / (TIP - SHOULDER)).min(1.0);
                    let half = HALF * (1.0 - t.powf(1.9));
                    // Horizontal gap, shortened where the side leans over.
                    let slope = HALF * 1.9 * t.powf(0.9) / (TIP - SHOULDER);
                    (ax - half) / (1.0 + slope * slope).sqrt() + (y - TIP).max(0.0)
                }
            }
            LogoShape::None => 1.0,
        }
    }
}

/// The move that suits each logo: what `--effect signature` plays.
pub fn signature(name: &str) -> crate::image::Effect {
    use crate::image::Effect;
    match name {
        // Swirls, wheels and rings turn.
        "debian" | "nixos" | "ubuntu" | "kubuntu" | "void" | "fedora" | "centos" => Effect::Rotate,
        // Peaks and mountains rise.
        "arch" | "alpine" | "archcraft" | "arcolinux" | "artix" => Effect::Rise,
        // Creatures rock on their feet.
        "tux" | "freebsd" | "openbsd" | "puppy" | "parrot" => Effect::Swing,
        "raspbian" => Effect::Heartbeat,
        // Slack: leans back and takes its time.
        "slackware" => Effect::Lean,
        "kali" | "tails" => Effect::Glitch,
        // Blocks and tiles turn over.
        "manjaro" | "windows" => Effect::Flip,
        "macos" => Effect::Shine,
        _ => Effect::Wave,
    }
}

/// A colour that still reads on a dark terminal: dark brand colours are
/// lifted when they are the only thing drawn.
fn readable([r, g, b]: [u8; 3]) -> [u8; 3] {
    let luma = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
    if luma >= 110.0 {
        return [r, g, b];
    }
    let lift = (110.0 - luma) / (255.0 - luma);
    let up = |c: u8| (c as f32 + (255.0 - c as f32) * lift).round() as u8;
    [up(r), up(g), up(b)]
}

/// Render the image logo for `name` on a plate of `shape`, or `None` if
/// there is no emblem for it. Ready-made pictures ignore the shape.
pub fn render(name: &str, shape: LogoShape) -> Option<Frame> {
    let emblem = EMBLEMS.iter().find(|e| e.name == name)?;
    let decoded = image::load_from_memory(emblem.png).ok()?;
    let delay = Duration::from_millis(100);
    let Some(brand) = emblem.color else {
        let art = decoded.to_rgba8();
        let (width, height) = art.dimensions();
        return Some(Frame { width, height, rgba: art.into_raw(), delay });
    };
    let (scale, shift) = shape.mark();
    let mark_px = (SIZE as f32 * scale) as u32;
    let mask = image::imageops::resize(&decoded.to_luma8(), mark_px, mark_px, FilterType::Triangle);
    let left = (SIZE - mark_px) / 2;
    let top = (left as f32 + SIZE as f32 * shift).max(0.0) as u32;

    // On a filled plate the mark is white on the brand colour; a ring or no
    // plate at all leaves the mark itself in the brand colour.
    let filled = !matches!(shape, LogoShape::Ring | LogoShape::None);
    let [r, g, b] = if filled { brand } else { readable(brand) };
    /// Width of the ring's rim, in units of half the canvas.
    const RIM: f32 = 0.11;

    let centre = SIZE as f32 / 2.0;
    let radius = centre - 1.0;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (nx, ny) = ((x as f32 + 0.5 - centre) / radius, (y as f32 + 0.5 - centre) / radius);
            // Distance in pixels gives an antialiased edge.
            let d = shape.distance(nx, ny) * radius;
            let plate = match shape {
                LogoShape::Ring => (0.5 - d).min(d + RIM * radius + 0.5).clamp(0.0, 1.0),
                _ => (0.5 - d).clamp(0.0, 1.0),
            };
            let in_mark = (left..left + mark_px).contains(&x) && (top..top + mark_px).contains(&y);
            let m = if in_mark { mask.get_pixel(x - left, y - top).0[0] as f32 / 255.0 } else { 0.0 };
            if filled {
                let mix = |c: u8| (c as f32 + (255.0 - c as f32) * m).round() as u8;
                // Outside the plate the pixel keeps its colour (at alpha 0)
                // so later resizes don't bleed a dark fringe into the edge.
                rgba.extend_from_slice(&[mix(r), mix(g), mix(b), (plate * 255.0).round() as u8]);
            } else {
                rgba.extend_from_slice(&[r, g, b, (plate.max(m) * 255.0).round() as u8]);
            }
        }
    }
    Some(Frame { width: SIZE, height: SIZE, rgba, delay })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_emblem_renders() {
        for name in names() {
            let f = render(name, LogoShape::Circle).unwrap_or_else(|| panic!("{name} does not render"));
            assert_eq!(f.rgba.len(), (f.width * f.height * 4) as usize);
            // Transparent corner, and something opaque to look at.
            assert_eq!(f.rgba[3], 0, "{name}");
            assert!(f.rgba.chunks_exact(4).filter(|p| p[3] == 255).count() > 1000, "{name}");
        }
    }

    const SHAPES: [LogoShape; 6] = [
        LogoShape::Circle,
        LogoShape::Squircle,
        LogoShape::Hexagon,
        LogoShape::Shield,
        LogoShape::Ring,
        LogoShape::None,
    ];

    #[test]
    fn every_shape_draws_something_of_its_own() {
        let opaque = |f: &Frame| f.rgba.chunks_exact(4).filter(|p| p[3] == 255).count();
        let mut seen = Vec::new();
        for shape in SHAPES {
            let f = render("arch", shape).unwrap();
            assert_eq!(f.rgba[3], 0, "{shape:?}: corner");
            assert!(opaque(&f) > 1000, "{shape:?}");
            assert!(!seen.contains(&f.rgba), "{shape:?} repeats another shape");
            seen.push(f.rgba);
        }
        // Filled plates cover most of the canvas; a ring and a bare mark don't.
        let area = |s| opaque(&render("arch", s).unwrap()) as f32 / (SIZE * SIZE) as f32;
        assert!(area(LogoShape::Squircle) > area(LogoShape::Circle));
        assert!(area(LogoShape::Hexagon) > 0.5 && area(LogoShape::Shield) > 0.5);
        assert!(area(LogoShape::Ring) < 0.5 && area(LogoShape::None) < 0.5);
    }

    #[test]
    fn plates_are_symmetric_and_stay_on_the_canvas() {
        for shape in SHAPES {
            for i in 0..=40 {
                let t = i as f32 / 20.0 - 1.0;
                // Nothing reaches past the edge of the canvas.
                assert!(shape.distance(t, -1.02) > 0.0 && shape.distance(t, 1.02) > 0.0, "{shape:?}");
                assert!(shape.distance(-1.02, t) > 0.0 && shape.distance(1.02, t) > 0.0, "{shape:?}");
                assert_eq!(shape.distance(0.3, t), shape.distance(-0.3, t), "{shape:?}");
            }
        }
    }

    #[test]
    fn signatures_are_real_effects_and_the_bare_mark_uses_them() {
        use crate::image::Effect;
        for name in names() {
            let effect = signature(name);
            assert!(!matches!(effect, Effect::Signature | Effect::None | Effect::Matrix | Effect::Type), "{name}");
            assert_eq!(LogoShape::None.effect_for(name), effect);
            assert_eq!(LogoShape::Circle.effect_for(name), Effect::Spin);
        }
        assert_eq!(signature("debian"), Effect::Rotate);
        assert_eq!(signature("arch"), Effect::Rise);
        assert_eq!(signature("tux"), Effect::Swing);
    }

    #[test]
    fn dark_brands_are_lifted_when_drawn_alone() {
        let tux = render("tux", LogoShape::None).unwrap();
        let p = tux.rgba.chunks_exact(4).find(|p| p[3] == 255).unwrap();
        assert!(p[0] > 100 && p[1] > 100 && p[2] > 100);
    }

    #[test]
    fn every_ascii_logo_has_an_emblem() {
        for logo in crate::logo::ALL {
            assert!(names().any(|n| n == logo.name), "no emblem for {}", logo.name);
        }
    }
}
