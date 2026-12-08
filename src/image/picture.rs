use std::time::Duration;

use super::accent;
use super::loader::ImageAsset;

/// A frame as the terminal wants it: sixel data, or pixels already scaled
/// for the Kitty protocol.
#[derive(Clone)]
pub struct EncodedFrame {
    pub delay: Duration,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

pub enum Body {
    /// Decoded pixels, to be scaled and encoded for whatever terminal.
    Asset(ImageAsset),
    /// Straight from the cache: only the protocol it was encoded for can
    /// show it.
    Encoded { frames: Vec<EncodedFrame>, has_alpha: bool },
}

/// The logo picture and what the layout needs to know about it.
pub struct Picture {
    /// Width over height.
    pub aspect: f32,
    /// Its most prominent colour, for the accent.
    pub dominant: Option<(u8, u8, u8)>,
    pub body: Body,
    /// Where to keep the encoded frames for next time, if anywhere.
    pub store: Option<crate::cache::Slot>,
}

impl Picture {
    pub fn from_asset(asset: ImageAsset) -> Self {
        let first = &asset.frames[0];
        Picture {
            aspect: first.width as f32 / first.height.max(1) as f32,
            dominant: accent::dominant(first),
            body: Body::Asset(asset),
            store: None,
        }
    }
}
