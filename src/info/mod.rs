mod custom;
mod modules;
mod platform;

use crate::config::Config;

pub use custom::CustomModule;
pub use modules::{Ctx, InfoLine, LineKind, ALL_MODULES};

/// How much to show when no explicit module list is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Detail {
    /// The essentials: OS, kernel, uptime, shell, CPU, memory.
    Minimal,
    /// A balanced overview (default).
    Normal,
    /// Every module there is.
    Full,
}

impl Detail {
    pub fn parse(s: &str) -> anyhow::Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "minimal" => Ok(Detail::Minimal),
            "normal" => Ok(Detail::Normal),
            "full" => Ok(Detail::Full),
            _ => Err(anyhow::anyhow!("detail expects minimal|normal|full")),
        }
    }

    /// The preset plus the user's own modules, which go at the end of the
    /// list, above the closing blank line and colour swatches.
    pub fn modules_with(self, custom: &[CustomModule]) -> Vec<String> {
        let mut names = self.modules();
        let tail = names
            .iter()
            .rposition(|n| n != "break" && n != "colors")
            .map_or(0, |i| i + 1);
        let extra: Vec<String> = custom
            .iter()
            .map(|m| m.name.clone())
            .filter(|n| !names.contains(n))
            .collect();
        names.splice(tail..tail, extra);
        names
    }

    pub fn modules(self) -> Vec<String> {
        let names: Vec<&str> = match self {
            Detail::Minimal => vec![
                "title", "separator", "os", "kernel", "uptime", "shell", "cpu", "memory",
            ],
            Detail::Normal => vec![
                "title", "separator", "os", "host", "kernel", "uptime", "packages", "shell",
                "terminal", "de", "wm", "cpu", "gpu", "memory", "swap", "disk", "localip",
                "battery", "locale", "break", "colors",
            ],
            Detail::Full => ALL_MODULES.iter().map(|(name, _)| *name).collect(),
        };
        names.into_iter().map(String::from).collect()
    }
}

/// Render every configured module once, in order.
pub fn collect(cfg: &Config) -> Vec<InfoLine> {
    // Start every custom command that is going to be shown before doing
    // anything else, so they run while the built-in modules are gathered.
    let mut running: Vec<(&CustomModule, Option<custom::Running>)> = cfg
        .custom
        .iter()
        .filter(|m| cfg.modules.contains(&m.name))
        .map(|m| (m, Some(custom::spawn(m))))
        .collect();

    let mut ctx = Ctx::new(!cfg.live);
    let mut out = Vec::new();
    for name in &cfg.modules {
        // A custom module wins over a built-in of the same name.
        if let Some((module, run)) = running.iter_mut().find(|(m, _)| &m.name == name) {
            if let Some(run) = run.take() {
                // Without an icon of its own it gets the generic one.
                let icon = module.icon.clone().or_else(|| Some("\u{f105}".to_string()));
                out.extend(
                    run.finish()
                        .into_iter()
                        .map(|v| InfoLine::field(module.label(), v).with_icon(icon.clone())),
                );
            }
            continue;
        }
        match modules::render(name, &mut ctx) {
            Some(lines) => out.extend(lines),
            None => out.push(InfoLine::field(name, "(unknown module)")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_only_name_real_modules_and_grow() {
        let known = |m: &String| ALL_MODULES.iter().any(|(n, _)| n == m);
        let (min, normal, full) =
            (Detail::Minimal.modules(), Detail::Normal.modules(), Detail::Full.modules());
        assert!(min.iter().chain(&normal).all(known));
        assert!(min.iter().all(|m| normal.contains(m)));
        assert!(normal.iter().all(|m| full.contains(m)));
        assert!(min.len() < normal.len() && normal.len() < full.len());
    }

    #[test]
    fn custom_modules_join_a_preset_above_the_swatches() {
        let custom = vec![CustomModule {
            name: "song".into(),
            label: None,
            command: "true".into(),
            timeout: None,
            icon: None,
        }];
        let normal = Detail::Normal.modules_with(&custom);
        let at = normal.iter().position(|n| n == "song").unwrap();
        assert_eq!(&normal[at + 1..], ["break", "colors"]);
        assert_eq!(Detail::Minimal.modules_with(&custom).last().unwrap(), "song");
    }
}
