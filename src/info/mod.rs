mod modules;
mod platform;

use crate::config::Config;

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
    let mut ctx = Ctx::new(!cfg.live);
    let mut out = Vec::new();
    for name in &cfg.modules {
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
}
