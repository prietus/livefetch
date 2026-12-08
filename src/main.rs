mod cli;
mod config;
mod export;
mod image;
mod info;
mod layout;
mod logo;
mod terminal;

use anyhow::Result;
use clap::Parser;

fn main() -> Result<()> {
    let args = cli::Args::parse();

    if let Some(shell) = args.completions {
        use clap::CommandFactory;
        let mut cmd = cli::Args::command();
        clap_complete::generate(shell, &mut cmd, "livefetch", &mut std::io::stdout());
        return Ok(());
    }

    if args.man {
        use clap::CommandFactory;
        clap_mangen::Man::new(cli::Args::command()).render(&mut std::io::stdout())?;
        return Ok(());
    }

    if args.gen_config {
        let path = config::generate(args.config.as_deref())?;
        println!("Wrote {}", path.display());
        return Ok(());
    }

    if args.list_modules {
        let width = info::ALL_MODULES.iter().map(|(n, _)| n.len()).max().unwrap_or(0);
        for (name, desc) in info::ALL_MODULES {
            println!("  {name:width$}  {desc}");
        }
        // The user's own, from the config file.
        let custom = config::load(args.config.as_deref()).map(|c| c.custom).unwrap_or_default();
        if !custom.is_empty() {
            println!("\nCustom (from your config):");
            for m in &custom {
                println!("  {:width$}  {}", m.name, m.command);
            }
        }
        return Ok(());
    }

    if args.list_logos {
        println!("  {:<12} image  ascii", "name");
        for (name, image, ascii) in logo::catalogue() {
            let mark = |yes: bool| if yes { "  x  " } else { "     " };
            println!("  {name:<12} {}  {}", mark(image), mark(ascii));
        }
        if let Some(dir) = logo::user_dir() {
            println!("\nYour own <name>.gif/.webp/.png/.jpg in {} take precedence.", dir.display());
        }
        return Ok(());
    }

    let mut cfg = config::load(args.config.as_deref())?.merge_cli(&args);

    let mut term = terminal::cell_pixel_size();
    let proto = terminal::detect_protocol(&cfg, &term);
    if proto == terminal::Protocol::Sixel {
        // Sixel pictures are sized in pixels, so the cell size must be right.
        term = terminal::wait_until_settled(term);
    }

    use terminal::Protocol;
    let load = |path: &std::path::Path| -> Result<image::ImageAsset> {
        let mut asset = image::load(path)?;
        image::chroma::apply(&mut asset, cfg.chroma, cfg.chroma_fill, cfg.chroma_tolerance);
        Ok(asset)
    };
    let mut image = cfg.image_path.as_deref().map(load).transpose()?;

    // No `--image`: fall back to a logo of the system. In order of preference,
    // a picture from the user's logos folder, the built-in image logo (a
    // spinning coin), and the ASCII art for terminals without graphics.
    let names = logo::candidates(&cfg.logo);
    // An exported picture can always hold a picture, whatever the terminal.
    let exporting = args.export.is_some();
    let graphics = matches!(proto, Protocol::Kitty | Protocol::Iterm2 | Protocol::Sixel);
    let want_image_logo = match cfg.logo_style {
        logo::LogoStyle::Ascii => false,
        logo::LogoStyle::Image => exporting || proto != Protocol::None,
        logo::LogoStyle::Auto => exporting || graphics,
    };
    if image.is_none() && want_image_logo {
        image = match logo::user_file(&names) {
            Some(path) => Some(load(&path)?),
            None => names.iter().find_map(|n| logo::emblem::render(n)).map(|frame| {
                image::ImageAsset {
                    kind: image::SourceKind::Static,
                    frames: vec![frame],
                    raw: Vec::new(),
                }
            }),
        };
        if let Some(asset) = &image {
            // Out of the box a logo plays once: a still one spins, an
            // animated one runs through its own frames.
            if asset.frames.len() == 1 {
                cfg.effect = cfg.effect.or(Some(image::Effect::Spin));
            } else if !cfg.live && cfg.loops.is_none() && cfg.duration.is_none() {
                cfg.loops = Some(1);
            }
        }
    }
    let ascii_logo = if image.is_none() { logo::ascii_for(&names) } else { None };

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

    if let Some(path) = &args.export {
        return export::run(&cfg, image, ascii_logo, path);
    }

    layout::run(cfg, image, ascii_logo, proto, term)
}
