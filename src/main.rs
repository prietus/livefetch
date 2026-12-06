mod cli;
mod config;
mod image;
mod info;
mod layout;
mod logo;
mod terminal;

use anyhow::Result;
use clap::Parser;

fn main() -> Result<()> {
    let args = cli::Args::parse();

    if args.list_modules {
        let width = info::ALL_MODULES.iter().map(|(n, _)| n.len()).max().unwrap_or(0);
        for (name, desc) in info::ALL_MODULES {
            println!("  {name:width$}  {desc}");
        }
        return Ok(());
    }

    if args.list_logos {
        for l in logo::ALL {
            println!("  {}", l.name);
        }
        return Ok(());
    }

    let mut cfg = config::load(args.config.as_deref())?.merge_cli(&args);

    let term = terminal::cell_pixel_size();
    let proto = terminal::detect_protocol(&cfg, &term);

    let mut image = match cfg.image_path.as_deref() {
        Some(path) => {
            let mut asset = image::load(path)?;
            image::chroma::apply(&mut asset, cfg.chroma, cfg.chroma_fill, cfg.chroma_tolerance);
            Some(asset)
        }
        None => None,
    };

    let mut ascii_logo = if image.is_none() {
        logo::lookup(&cfg.logo)
    } else {
        None
    };

    // No image of the user's own: show the built-in image logo (a spinning
    // coin) rather than the ASCII one, which stays as the fallback for
    // terminals without graphics and distros without an emblem.
    use terminal::Protocol;
    let want_emblem = match cfg.logo_style {
        logo::LogoStyle::Ascii => false,
        logo::LogoStyle::Image => proto != Protocol::None,
        logo::LogoStyle::Auto => {
            matches!(proto, Protocol::Kitty | Protocol::Iterm2 | Protocol::Sixel)
        }
    };
    if image.is_none() && want_emblem {
        if let Some(frame) = ascii_logo.and_then(|l| logo::emblem::render(l.name)) {
            image = Some(image::ImageAsset {
                kind: image::SourceKind::Static,
                frames: vec![frame],
                raw: Vec::new(),
            });
            ascii_logo = None;
            // Out of the box the coin spins.
            cfg.effect = cfg.effect.or(Some(image::Effect::Spin));
        }
    }

    // Still pictures: asking for an effect and asking for playback imply each
    // other, so neither `--effect spin` nor `--live` alone leaves it frozen.
    if let Some(asset) = image.as_mut().filter(|a| a.frames.len() == 1) {
        let wants_play = cfg.live || cfg.loops.is_some() || cfg.duration.is_some();
        let effect = match cfg.effect {
            Some(e) => e,
            None if wants_play => image::Effect::Spin,
            None => image::Effect::None,
        };
        if image::effect::apply(asset, effect) && !wants_play {
            cfg.loops = Some(1);
        }
    }

    // The ASCII logo gets one sweep of its shine by default, like the coin's
    // one turn, but only when someone is watching.
    if ascii_logo.is_some() && cfg.effect != Some(image::Effect::None) {
        use crossterm::tty::IsTty;
        let wants_play = cfg.live || cfg.loops.is_some() || cfg.duration.is_some();
        if !wants_play && std::io::stdout().is_tty() {
            cfg.loops = Some(1);
        }
    }

    layout::run(cfg, image, ascii_logo, proto, term)
}
