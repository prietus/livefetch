use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::cli::{Args, ProtocolArg};
use crate::info::{CustomModule, Detail};
use crate::layout::{Border, Gradient, Icons, LogoPosition, Reveal, Swatch};
use crate::logo::{LogoShape, LogoStyle};
use crate::image::{Accent, ChromaFill, ChromaKey, Effect, Particles};

#[derive(Debug, Clone)]
pub struct Config {
    pub image_path: Option<PathBuf>,
    pub protocol: ProtocolPref,
    pub image_cols: u16,
    pub animate: bool,
    pub live: bool,
    /// Stop the animation after this many loops.
    pub loops: Option<u32>,
    /// Stop the animation after this long.
    pub duration: Option<Duration>,
    pub accent: Accent,
    pub modules: Vec<String>,
    pub chroma: ChromaKey,
    pub chroma_fill: ChromaFill,
    pub chroma_tolerance: u8,
    pub logo: String,
    pub effect: Option<Effect>,
    pub logo_style: LogoStyle,
    pub reveal: Reveal,
    pub logo_position: LogoPosition,
    /// Columns between the logo and the info.
    pub gap: u16,
    /// Text between a label and its value.
    pub separator: String,
    /// Line the values up in a column.
    pub align: bool,
    pub swatch: Swatch,
    /// User-defined modules, usable by name in `modules`.
    pub custom: Vec<CustomModule>,
    pub particles: Option<Particles>,
    pub logo_shape: LogoShape,
    pub icons: Icons,
    pub gradient: Gradient,
    pub border: Border,
    /// Under `--live`, gather the info again this often.
    pub refresh: Option<Duration>,
}

#[derive(Debug, Clone, Copy)]
pub enum ProtocolPref {
    Auto,
    Kitty,
    Iterm2,
    Sixel,
    Ansi,
    None,
}

impl From<&ProtocolArg> for ProtocolPref {
    fn from(p: &ProtocolArg) -> Self {
        match p {
            ProtocolArg::Auto => ProtocolPref::Auto,
            ProtocolArg::Kitty => ProtocolPref::Kitty,
            ProtocolArg::Iterm2 => ProtocolPref::Iterm2,
            ProtocolArg::Sixel => ProtocolPref::Sixel,
            ProtocolArg::Ansi => ProtocolPref::Ansi,
            ProtocolArg::None => ProtocolPref::None,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
struct FileConfig {
    image: Option<PathBuf>,
    protocol: Option<String>,
    image_cols: Option<u16>,
    animate: Option<bool>,
    live: Option<bool>,
    loops: Option<u32>,
    duration: Option<f64>,
    accent: Option<String>,
    detail: Option<String>,
    modules: Option<Vec<String>>,
    chroma: Option<String>,
    chroma_fill: Option<String>,
    chroma_tolerance: Option<u8>,
    logo: Option<String>,
    effect: Option<String>,
    logo_style: Option<String>,
    reveal: Option<String>,
    logo_position: Option<String>,
    gap: Option<u16>,
    separator: Option<String>,
    align: Option<bool>,
    swatch: Option<String>,
    custom: Option<Vec<CustomModule>>,
    particles: Option<String>,
    logo_shape: Option<String>,
    icons: Option<String>,
    gradient: Option<String>,
    border: Option<String>,
    refresh: Option<f64>,
}

pub fn load(path: Option<&Path>) -> Result<Config> {
    let file_cfg = match resolve_config_path(path) {
        Some(p) if p.exists() => {
            let txt = fs::read_to_string(&p)
                .with_context(|| format!("reading config {}", p.display()))?;
            serde_json::from_str::<FileConfig>(&txt)
                .with_context(|| format!("parsing config {}", p.display()))?
        }
        _ => FileConfig::default(),
    };

    let protocol = match file_cfg.protocol.as_deref() {
        Some("kitty") => ProtocolPref::Kitty,
        Some("iterm2") => ProtocolPref::Iterm2,
        Some("sixel") => ProtocolPref::Sixel,
        Some("ansi") => ProtocolPref::Ansi,
        Some("none") => ProtocolPref::None,
        _ => ProtocolPref::Auto,
    };

    let chroma = file_cfg
        .chroma
        .as_deref()
        .map(ChromaKey::parse)
        .transpose()?
        .unwrap_or(ChromaKey::None);
    let chroma_fill = file_cfg
        .chroma_fill
        .as_deref()
        .map(ChromaFill::parse)
        .transpose()?
        .unwrap_or(ChromaFill::Edges);

    let accent = file_cfg
        .accent
        .as_deref()
        .map(Accent::parse)
        .transpose()?
        .unwrap_or(Accent::Auto);

    let effect = file_cfg.effect.as_deref().map(Effect::parse).transpose()?;
    let logo_style = file_cfg
        .logo_style
        .as_deref()
        .map(LogoStyle::parse)
        .transpose()?
        .unwrap_or(LogoStyle::Auto);

    let detail = file_cfg
        .detail
        .as_deref()
        .map(Detail::parse)
        .transpose()?
        .unwrap_or(Detail::Normal);

    let custom = file_cfg.custom.unwrap_or_default();

    Ok(Config {
        image_path: file_cfg.image,
        protocol,
        image_cols: file_cfg.image_cols.unwrap_or(34),
        animate: file_cfg.animate.unwrap_or(true),
        live: file_cfg.live.unwrap_or(false),
        loops: file_cfg.loops,
        duration: file_cfg.duration.and_then(secs),
        accent,
        modules: file_cfg.modules.unwrap_or_else(|| detail.modules_with(&custom)),
        chroma,
        chroma_fill,
        chroma_tolerance: file_cfg.chroma_tolerance.unwrap_or(24),
        logo: file_cfg.logo.unwrap_or_else(|| "auto".to_string()),
        effect,
        logo_style,
        reveal: file_cfg
            .reveal
            .as_deref()
            .map(Reveal::parse)
            .transpose()?
            .unwrap_or(Reveal::None),
        logo_position: file_cfg
            .logo_position
            .as_deref()
            .map(LogoPosition::parse)
            .transpose()?
            .unwrap_or(LogoPosition::Left),
        gap: file_cfg.gap.unwrap_or(2),
        separator: file_cfg.separator.unwrap_or_else(|| ": ".to_string()),
        align: file_cfg.align.unwrap_or(false),
        swatch: file_cfg
            .swatch
            .as_deref()
            .map(Swatch::parse)
            .transpose()?
            .unwrap_or(Swatch::Blocks),
        custom,
        particles: file_cfg.particles.as_deref().map(Particles::parse).transpose()?,
        logo_shape: file_cfg.logo_shape.as_deref().map(LogoShape::parse).transpose()?.unwrap_or_default(),
        icons: file_cfg.icons.as_deref().map(Icons::parse).transpose()?.unwrap_or(Icons::Off),
        gradient: file_cfg
            .gradient
            .as_deref()
            .map(Gradient::parse)
            .transpose()?
            .unwrap_or(Gradient::Off),
        border: file_cfg.border.as_deref().map(Border::parse).transpose()?.unwrap_or(Border::None),
        refresh: file_cfg.refresh.and_then(refresh_interval),
    })
}

impl Config {
    pub fn merge_cli(mut self, args: &Args) -> Self {
        if let Some(p) = &args.image {
            self.image_path = Some(p.clone());
        }
        if let Some(p) = &args.protocol {
            self.protocol = p.into();
        }
        if let Some(c) = args.image_cols {
            self.image_cols = c;
        }
        if args.no_animate {
            self.animate = false;
        }
        if args.live {
            self.live = true;
        }
        if args.loops.is_some() {
            self.loops = args.loops;
        }
        if let Some(d) = args.duration {
            self.duration = secs(d);
        }
        if let Some(a) = args.accent {
            self.accent = a;
        }
        if let Some(m) = &args.modules {
            self.modules = m.clone();
        } else if let Some(d) = args.detail {
            self.modules = d.modules_with(&self.custom);
        }
        if let Some(c) = args.chroma {
            self.chroma = c;
        }
        if let Some(f) = args.chroma_fill {
            self.chroma_fill = f;
        }
        if let Some(t) = args.chroma_tolerance {
            self.chroma_tolerance = t;
        }
        if let Some(l) = &args.logo {
            self.logo = l.clone();
        }
        if args.effect.is_some() {
            self.effect = args.effect;
        }
        if let Some(s) = args.logo_style {
            self.logo_style = s;
        }
        if let Some(r) = args.reveal {
            self.reveal = r;
        }
        if let Some(p) = args.logo_position {
            self.logo_position = p;
        }
        if let Some(g) = args.gap {
            self.gap = g;
        }
        if let Some(s) = &args.separator {
            self.separator = s.clone();
        }
        if args.align {
            self.align = true;
        }
        if let Some(s) = args.swatch {
            self.swatch = s;
        }
        if args.particles.is_some() {
            self.particles = args.particles;
        }
        if let Some(s) = args.logo_shape {
            self.logo_shape = s;
        }
        if let Some(i) = args.icons {
            self.icons = i;
        }
        if let Some(g) = args.gradient {
            self.gradient = g;
        }
        if let Some(b) = args.border {
            self.border = b;
        }
        if let Some(r) = args.refresh {
            self.refresh = refresh_interval(r);
        }
        self
    }
}

/// Every setting with a fixed default, spelled out. `image`, `modules`,
/// `effect`, `loops` and `duration` are left out: setting them changes what
/// livefetch does out of the box.
pub const SAMPLE: &str = r#"{
  "protocol": "auto",
  "image_cols": 34,
  "animate": true,
  "live": false,
  "accent": "auto",
  "detail": "normal",
  "logo": "auto",
  "logo_style": "auto",
  "logo_shape": "circle",
  "reveal": "none",
  "logo_position": "left",
  "gap": 2,
  "separator": ": ",
  "align": false,
  "swatch": "blocks",
  "icons": "off",
  "gradient": "none",
  "border": "none",
  "custom": [],
  "chroma": "none",
  "chroma_fill": "edges",
  "chroma_tolerance": 24
}
"#;

/// Write the starter config, refusing to replace a file that is already there.
pub fn generate(explicit: Option<&Path>) -> Result<PathBuf> {
    let path = resolve_config_path(explicit).context("no home directory to put the config in")?;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    use std::io::Write;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .with_context(|| format!("not writing {} (it may already exist)", path.display()))?;
    file.write_all(SAMPLE.as_bytes())?;
    Ok(path)
}

/// A refresh period, never shorter than a quarter of a second.
fn refresh_interval(s: f64) -> Option<Duration> {
    secs(s).map(|d| d.max(Duration::from_millis(250)))
}

/// Seconds → Duration; nonsense (negative, NaN, absurdly large) means "unset".
fn secs(s: f64) -> Option<Duration> {
    Duration::try_from_secs_f64(s).ok()
}

fn resolve_config_path(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return Some(p.to_path_buf());
    }
    config_dir().map(|d| d.join("config.json"))
}

/// `~/.config/livefetch` (honouring `XDG_CONFIG_HOME`), `%APPDATA%\livefetch`
/// on Windows.
pub fn config_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.map(|b| b.join("livefetch"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_config_loads_and_is_not_overwritten() {
        let dir = std::env::temp_dir().join(format!("livefetch-cfg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("config.json");
        assert_eq!(generate(Some(&path)).unwrap(), path);
        let cfg = load(Some(&path)).unwrap();
        assert_eq!(cfg.image_cols, 34);
        assert_eq!(cfg.chroma_tolerance, 24);
        assert!(cfg.animate && !cfg.live);
        assert!(generate(Some(&path)).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
