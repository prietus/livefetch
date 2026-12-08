mod ansi;
mod ascii_logo;
mod iterm2;
mod kitty;
mod sixel;

use std::io::Write;
use std::time::Duration;

use anyhow::Result;

use crate::image::{Body, EncodedFrame, Picture};
use crate::terminal::{CellSize, Protocol};

pub use ascii_logo::{AsciiEffect, AsciiLogoRenderer};

/// A renderer paints one frame of an animation.
///
/// The caller has already saved the cursor with DECSC (`ESC 7`) at the top-left of
/// the image area. Each `render_frame` MUST start by restoring the cursor
/// (`ESC 8`) so positioning works regardless of where the previous frame left it.
pub trait Renderer {
    fn render_frame(&mut self, out: &mut dyn Write, frame_idx: usize) -> Result<Duration>;

    fn frame_count(&self) -> usize;

    /// Paint the picture at rest: what is shown when nothing is playing and
    /// what a bounded animation ends on. The first frame, unless a renderer
    /// knows better.
    fn render_rest(&mut self, out: &mut dyn Write) -> Result<()> {
        self.render_frame(out, 0).map(|_| ())
    }

    fn finish(&mut self, _out: &mut dyn Write) -> Result<()> {
        Ok(())
    }
}

/// Where a renderer leaves its encoded frames for the next run.
pub struct Keep {
    slot: crate::cache::Slot,
    aspect: f32,
    dominant: Option<(u8, u8, u8)>,
}

impl Keep {
    pub fn save(&self, has_alpha: bool, frames: &[EncodedFrame]) {
        crate::cache::save(&self.slot, self.aspect, self.dominant, has_alpha, frames);
    }
}

/// `area_cells` is the space the logo occupies; `natural_rows` how tall the
/// picture itself is at that width, which is what it gets scaled to.
pub fn build(
    proto: Protocol,
    picture: Picture,
    area_cells: (u16, u16),
    natural_rows: u16,
    cell: CellSize,
) -> Box<dyn Renderer> {
    let keep = picture.store.map(|slot| Keep {
        slot,
        aspect: picture.aspect,
        dominant: picture.dominant,
    });
    let fit = (area_cells.0, natural_rows.max(1));
    match (proto, picture.body) {
        (Protocol::Kitty, Body::Asset(asset)) => Box::new(kitty::KittyRenderer::new(asset, fit, cell, keep)),
        (Protocol::Kitty, Body::Encoded { frames, .. }) => {
            Box::new(kitty::KittyRenderer::from_encoded(frames, fit))
        }
        (Protocol::Sixel, Body::Asset(asset)) => {
            Box::new(sixel::SixelRenderer::new(asset, area_cells, fit, cell, keep))
        }
        (Protocol::Sixel, Body::Encoded { frames, has_alpha }) => {
            Box::new(sixel::SixelRenderer::from_encoded(frames, has_alpha, area_cells))
        }
        (Protocol::Iterm2, Body::Asset(asset)) => Box::new(iterm2::Iterm2Renderer::new(asset, area_cells)),
        (Protocol::Ansi | Protocol::None, Body::Asset(asset)) => {
            Box::new(ansi::AnsiRenderer::new(asset, area_cells, cell))
        }
        // Encoded frames only ever come from the cache of the protocol in
        // use; anything else has nothing it could draw.
        (_, Body::Encoded { .. }) => Box::new(Blank),
    }
}

struct Blank;

impl Renderer for Blank {
    fn render_frame(&mut self, _out: &mut dyn Write, _frame_idx: usize) -> Result<Duration> {
        Ok(Duration::from_millis(500))
    }

    fn frame_count(&self) -> usize {
        1
    }
}
