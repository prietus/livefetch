use std::path::PathBuf;

use clap::Parser;

#[derive(Parser, Debug)]
#[command(name = "livefetch", version, about = "Animated fastfetch-style system info")]
pub struct Args {
    /// Path to a gif / webp / png / jpg to display.
    #[arg(short, long)]
    pub image: Option<PathBuf>,

    /// Force a specific terminal image protocol.
    #[arg(long, value_enum)]
    pub protocol: Option<ProtocolArg>,

    /// Number of columns reserved for the image.
    #[arg(long)]
    pub image_cols: Option<u16>,

    /// Disable animation — render only the first frame.
    #[arg(long)]
    pub no_animate: bool,

    /// Stay open and keep animating the logo until Ctrl-C or a key press.
    #[arg(long)]
    pub live: bool,

    /// Play the animation N times, then leave the first frame and exit.
    #[arg(long, value_name = "N")]
    pub loops: Option<u32>,

    /// Play the animation for this many seconds, then leave the first frame
    /// and exit (e.g. `1.5`). Combined with `--loops`, whichever ends first wins.
    #[arg(long, value_name = "SECS")]
    pub duration: Option<f64>,

    /// Colour of the title and labels: `auto` (default) takes it from the
    /// image, `none` keeps the classic cyan, or give a `#RRGGBB`.
    #[arg(long, value_name = "COLOR", value_parser = crate::image::Accent::parse)]
    pub accent: Option<crate::image::Accent>,

    /// Path to a config file (JSON).
    #[arg(long)]
    pub config: Option<PathBuf>,

    /// How much system info to show: `minimal`, `normal` (default) or `full`.
    /// An explicit `--modules` list wins over this.
    #[arg(short, long, value_enum)]
    pub detail: Option<crate::info::Detail>,

    /// Override the module list, comma separated (e.g. os,kernel,cpu,memory).
    /// Run with `--list-modules` to see every available name.
    #[arg(long, value_delimiter = ',')]
    pub modules: Option<Vec<String>>,

    /// Print every available module with a short description and exit.
    #[arg(long)]
    pub list_modules: bool,

    /// Built-in distro logo to use when no `--image` is provided.
    /// `auto` (default) detects from /etc/os-release, `none` disables the fallback.
    /// Run `--list-logos` to see every built-in name.
    #[arg(long, value_name = "NAME")]
    pub logo: Option<String>,

    /// Animate a still picture. Plays one loop unless `--loops`, `--duration`
    /// or `--live` say otherwise. The built-in image logo spins by default; a
    /// static `--image` spins when one of those three flags is given. The
    /// ASCII logo knows `shine` (default), `rainbow` and `matrix`.
    #[arg(long, value_enum)]
    pub effect: Option<crate::image::Effect>,

    /// Instead of printing to the terminal, save the output (logo animation
    /// included) as a `.webp`, `.gif` or `.png` picture.
    #[arg(long, value_name = "FILE")]
    pub export: Option<PathBuf>,

    /// Entrance of the system info: `cascade` (line by line) or `type`
    /// (typed out). `none` (default) shows it all at once.
    #[arg(long, value_enum)]
    pub reveal: Option<crate::layout::Reveal>,

    /// Built-in logo to show when no `--image` is given: `auto` (default)
    /// picks the image logo on terminals with graphics and ASCII art
    /// elsewhere; `image` and `ascii` force one of them.
    #[arg(long, value_enum)]
    pub logo_style: Option<crate::logo::LogoStyle>,

    /// Print every built-in ASCII logo name and exit.
    #[arg(long)]
    pub list_logos: bool,

    /// Remove a solid background color from the image.
    /// Accepts: `none`, `auto` (sample image corners), `white`, `black`, or `#RRGGBB`.
    #[arg(long, value_name = "COLOR", value_parser = crate::image::ChromaKey::parse)]
    pub chroma: Option<crate::image::ChromaKey>,

    /// Which matching pixels to remove: `edges` (default) only clears the
    /// background connected to the image borders, `all` clears every match.
    #[arg(long, value_enum)]
    pub chroma_fill: Option<crate::image::ChromaFill>,

    /// Per-channel tolerance (0-255) when matching the chroma color.
    #[arg(long)]
    pub chroma_tolerance: Option<u8>,

    /// Write a starter config file with every default spelled out (to
    /// `--config`, or the default location) and exit. Never overwrites.
    #[arg(long)]
    pub gen_config: bool,

    /// Print a completion script for the given shell and exit.
    #[arg(long, value_enum, value_name = "SHELL")]
    pub completions: Option<clap_complete::Shell>,

    /// Print the manual page (roff) and exit.
    #[arg(long)]
    pub man: bool,
}

#[derive(Clone, Debug, clap::ValueEnum)]
pub enum ProtocolArg {
    Auto,
    Kitty,
    Iterm2,
    Sixel,
    Ansi,
    None,
}
