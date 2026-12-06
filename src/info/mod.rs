mod modules;
mod platform;

use crate::config::Config;

pub use modules::{Ctx, InfoLine, LineKind, ALL_MODULES};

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
