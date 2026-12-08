mod cache;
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

    // Gathering the info takes about as long as preparing the logo: do both
    // at once. Nothing below changes what the info depends on.
    let info_task = {
        let cfg = cfg.clone();
        std::thread::spawn(move || info::collect(&cfg))
    };

    let mut term = terminal::cell_pixel_size();
    let proto = terminal::detect_protocol(&cfg, &term);
    if proto == terminal::Protocol::Sixel {
        // Sixel pictures are sized in pixels, so the cell size must be right.
        term = terminal::wait_until_settled(term);
    }

    use terminal::Protocol;
    let load = |path: &std::path::Path, cfg: &config::Config| -> Result<image::ImageAsset> {
        let mut asset = image::load(path)?;
        image::chroma::apply(&mut asset, cfg.chroma, cfg.chroma_fill, cfg.chroma_tolerance);
        Ok(asset)
    };

    // The picture to show: `--image`, or failing that a logo of the system.
    // In order of preference, a picture from the user's logos folder, the
    // built-in image logo (a spinning coin), and the ASCII art for terminals
    // without graphics.
    let names = logo::candidates(&cfg.logo);
    // An exported picture can always hold a picture, whatever the terminal.
    let exporting = args.export.is_some();
    let graphics = matches!(proto, Protocol::Kitty | Protocol::Iterm2 | Protocol::Sixel);
    let want_image_logo = match cfg.logo_style {
        logo::LogoStyle::Ascii => false,
        logo::LogoStyle::Image => exporting || proto != Protocol::None,
        logo::LogoStyle::Auto => exporting || graphics,
    };
    enum Source {
        File(std::path::PathBuf),
        Emblem(String),
    }
    let is_logo = cfg.image_path.is_none();
    let source = match &cfg.image_path {
        Some(path) => Some(Source::File(path.clone())),
        None if want_image_logo => logo::user_file(&names).map(Source::File).or_else(|| {
            names
                .iter()
                .find(|n| logo::emblem::names().any(|e| e == n.as_str()))
                .map(|n| Source::Emblem(n.clone()))
        }),
        None => None,
    };

    // Everything that decides what the encoded logo looks like names its
    // place in the cache. Only sixel and Kitty pictures are worth keeping.
    let cacheable = !exporting && !args.no_cache && matches!(proto, Protocol::Kitty | Protocol::Sixel);
    let slot = source.as_ref().filter(|_| cacheable).and_then(|source| {
        let identity = match source {
            Source::File(path) => format!("file:{}", cache::file_identity(path)?),
            Source::Emblem(name) => format!("emblem:{name}:{:?}", cfg.logo_shape),
        };
        cache::slot(&format!(
            "{}|{identity}|{:?}|{:?}|{}|{:?}|{:?}|{}|{:?}|{}|{:?}|{}|{:?}|{:?}",
            env!("CARGO_PKG_VERSION"),
            cfg.chroma,
            cfg.chroma_fill,
            cfg.chroma_tolerance,
            cfg.effect,
            cfg.particles,
            cfg.live,
            cfg.loops,
            cfg.duration.is_some(),
            proto,
            layout::picture_cols(&cfg, &term),
            term.cell_px,
            term.sixel_colors,
        ))
    });

    let mut picture: Option<image::Picture> = None;
    let mut image: Option<image::ImageAsset> = None;
    if let Some((cached, loops)) = slot.as_ref().and_then(cache::load) {
        // Encoded by an earlier run with the very same settings.
        cfg.loops = loops;
        picture = Some(cached);
    } else if let Some(source) = &source {
        let mut asset = match source {
            Source::File(path) => load(path, &cfg)?,
            Source::Emblem(name) => {
                let frame = logo::emblem::render(name, cfg.logo_shape)
                    .ok_or_else(|| anyhow::anyhow!("no image logo for {name}"))?;
                image::ImageAsset { kind: image::SourceKind::Static, frames: vec![frame], raw: Vec::new() }
            }
        };
        if is_logo {
            // Out of the box a logo plays once: a still one moves the way
            // that suits its shape (a coin spins), an animated one runs
            // through its own frames.
            if asset.frames.len() == 1 {
                let fitting = match source {
                    Source::Emblem(name) => cfg.logo_shape.effect_for(name),
                    Source::File(_) => image::Effect::Spin,
                };
                cfg.effect = cfg.effect.or(Some(fitting));
            } else if !cfg.live && cfg.loops.is_none() && cfg.duration.is_none() {
                cfg.loops = Some(1);
            }
        }

        // `signature` stands for whatever suits the logo being drawn.
        if cfg.effect == Some(image::Effect::Signature) {
            cfg.effect = Some(match source {
                Source::Emblem(name) => logo::emblem::signature(name),
                Source::File(_) => image::Effect::Spin,
            });
        }

        // Still pictures: asking for an effect and asking for playback imply
        // each other, so neither `--effect spin` nor `--live` alone leaves
        // it frozen.
        if asset.frames.len() == 1 {
            let wants_play = cfg.live || cfg.loops.is_some() || cfg.duration.is_some();
            let effect = match cfg.effect {
                Some(e) => e,
                None if wants_play => image::Effect::Spin,
                None => image::Effect::None,
            };
            if image::effect::apply(&mut asset, effect) && !wants_play {
                cfg.loops = Some(1);
            }
        }

        // Particles ride on top of whatever the picture is doing, and are
        // worth a second look when nothing else says how long to play.
        if let Some(kind) = cfg.particles {
            let implicit = !cfg.live && cfg.duration.is_none() && args.loops.is_none();
            image::effect::particles(&mut asset, kind);
            if implicit && matches!(cfg.loops, None | Some(1)) {
                cfg.loops = Some(2);
            }
        }

        if exporting {
            image = Some(asset);
        } else {
            let mut fresh = image::Picture::from_asset(asset);
            fresh.store = slot.map(|mut slot| {
                slot.loops = cfg.loops;
                slot
            });
            picture = Some(fresh);
        }
    }
    let has_picture = picture.is_some() || image.is_some();
    let ascii_logo = if has_picture { None } else { logo::ascii_for(&names) };

    // The ASCII logo gets one sweep of its shine by default, like the coin's
    // one turn, but only when someone is watching.
    if ascii_logo.is_some() && (cfg.effect != Some(image::Effect::None) || cfg.particles.is_some()) {
        use crossterm::tty::IsTty;
        let wants_play = cfg.live || cfg.loops.is_some() || cfg.duration.is_some();
        if !wants_play && std::io::stdout().is_tty() {
            // Particles are worth a longer look than one pass of an effect.
            cfg.loops = Some(if cfg.particles.is_some() { 3 } else { 1 });
        }
    }

    let info = info_task.join().unwrap_or_default();
    if let Some(path) = &args.export {
        return export::run(&cfg, &info, image, ascii_logo, path);
    }

    layout::run(cfg, &info, picture, ascii_logo, proto, term)
}
