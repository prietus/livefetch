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
    /// ASCII logo knows `shine` (default), `rainbow`, `wave`, `glitch`,
    /// `matrix` and `type`. `signature` plays the move that suits the
    /// built-in logo.
    #[arg(long, value_enum)]
    pub effect: Option<crate::image::Effect>,

    /// The plate behind the built-in image logo. Each shape has its own
    /// default effect; `--effect` still overrides it.
    #[arg(long, value_enum)]
    pub logo_shape: Option<crate::logo::LogoShape>,

    /// Snow, rain or sparks drifting over the logo, image or ASCII.
    #[arg(long, value_enum)]
    pub particles: Option<crate::image::Particles>,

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

    /// Where the logo goes: `left` (default), `right` of the info, or on
    /// `top` of it.
    #[arg(long, value_enum)]
    pub logo_position: Option<crate::layout::LogoPosition>,

    /// Empty columns between the logo and the info (default 2). With the
    /// logo on top, any gap above 0 leaves one blank row.
    #[arg(long, value_name = "N")]
    pub gap: Option<u16>,

    /// Text between a label and its value (default `": "`).
    #[arg(long, value_name = "TEXT")]
    pub separator: Option<String>,

    /// Line the values up in a column.
    #[arg(long)]
    pub align: bool,

    /// Look of the `colors` module: `blocks` (default), `dots`, `bars`, or
    /// `none` to hide it.
    #[arg(long, value_enum)]
    pub swatch: Option<crate::layout::Swatch>,

    /// Nerd Font icons: `on` puts one before each label, `only` replaces
    /// the label. Plain `--icons` means `on`. Needs a Nerd Font.
    #[arg(long, value_enum, num_args = 0..=1, default_missing_value = "on")]
    pub icons: Option<crate::layout::Icons>,

    /// Fade the label colour from the first line to the last. Plain
    /// `--gradient` starts at the accent colour; or give `#RRGGBB,#RRGGBB`.
    #[arg(long, value_name = "COLORS", num_args = 0..=1, default_missing_value = "auto",
          value_parser = crate::layout::Gradient::parse)]
    pub gradient: Option<crate::layout::Gradient>,

    /// Draw a frame around the info, with the title set into its top edge.
    #[arg(long, value_enum)]
    pub border: Option<crate::layout::Border>,

    /// With `--live`: gather the info again every SECS seconds, so clocks
    /// and custom modules stay current.
    #[arg(long, value_name = "SECS")]
    pub refresh: Option<f64>,

    /// Do not read or write the logo cache (`~/.cache/livefetch`).
    #[arg(long)]
    pub no_cache: bool,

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
