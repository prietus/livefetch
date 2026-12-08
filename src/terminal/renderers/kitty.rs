use std::io::Write;
use std::time::Duration;

use anyhow::Result;
use base64::Engine;
use image::imageops::FilterType;
use image::{ImageBuffer, RgbaImage};

use crate::image::{EncodedFrame, Frame, ImageAsset};
use crate::terminal::CellSize;

use super::{Keep, Renderer};

/// Kitty graphics protocol renderer.
///
/// Strategy: upload every frame ONCE (each with its own image ID) on the first
/// render call, then the animation loop only emits lightweight placement
/// commands (~40 bytes each) reusing a single placement ID. Kitty overwrites
/// an existing placement atomically when (image_id, placement_id) reuses the
/// placement_id slot, so frames swap without the brief clear that you get when
/// re-transmitting image data under the same image ID.
pub struct KittyRenderer {
    frames: Vec<PreparedFrame>,
    /// Image IDs are allocated sequentially: frame `i` uses `base_id + i`.
    base_id: u32,
    placement_id: u32,
    cols: u16,
    rows: u16,
    /// Inside tmux the terminal never sees where tmux puts the pane, so the
    /// picture is drawn with placeholder characters that tmux moves around
    /// like any text, and every command travels through tmux's passthrough.
    tmux: bool,
    /// Have we sent all frames to the terminal yet?
    uploaded: bool,
    /// The image_id of the frame we placed last tick, so we can remove its
    /// placement after the next frame is in place.
    prev_placed: Option<u32>,
}

struct PreparedFrame {
    rgba: Vec<u8>,
    w: u32,
    h: u32,
    delay: Duration,
}

impl KittyRenderer {
    /// Frames already scaled by an earlier run.
    pub fn from_encoded(frames: Vec<EncodedFrame>, area_cells: (u16, u16)) -> Self {
        let frames: Vec<PreparedFrame> = frames
            .into_iter()
            .map(|f| PreparedFrame { rgba: f.data, w: f.width, h: f.height, delay: f.delay })
            .collect();
        Self::with_frames(frames, area_cells)
    }

    fn with_frames(mut frames: Vec<PreparedFrame>, (cols, rows): (u16, u16)) -> Self {
        let tmux = crate::terminal::in_tmux();
        if tmux {
            // Placeholder cells name their image in an 8-bit colour.
            frames.truncate(MAX_TMUX_FRAMES);
        }
        let count = frames.len() as u32;
        KittyRenderer {
            base_id: if tmux { alloc_small_id_range(count) } else { alloc_id_range(count) },
            frames,
            placement_id: 1,
            cols,
            rows: rows.clamp(1, DIACRITICS.len() as u16),
            tmux,
            uploaded: false,
            prev_placed: None,
        }
    }

    pub fn new(asset: ImageAsset, area_cells: (u16, u16), cell: CellSize, keep: Option<Keep>) -> Self {
        let (cols, rows) = area_cells;
        let (cell_w, cell_h) = cell.cell_px.unwrap_or((8, 16));
        let max_w_px = cols as u32 * cell_w as u32;
        let max_h_px = rows as u32 * cell_h as u32;

        let frames: Vec<_> = asset
            .frames
            .iter()
            .map(|f| prepare(f, max_w_px, max_h_px))
            .collect();
        if let Some(keep) = keep {
            let encoded: Vec<EncodedFrame> = frames
                .iter()
                .map(|f| EncodedFrame { delay: f.delay, width: f.w, height: f.h, data: f.rgba.clone() })
                .collect();
            keep.save(true, &encoded);
        }

        Self::with_frames(frames, (cols, rows))
    }

    fn upload_all(&mut self, out: &mut dyn Write) -> Result<()> {
        for (i, frame) in self.frames.iter().enumerate() {
            let id = self.frame_id(i);
            transmit_data(out, self.tmux, id, frame)?;
            if self.tmux {
                // A virtual placement: nothing is drawn until placeholder
                // cells carrying this image's id are printed.
                command(out, true, &format!("a=p,U=1,i={id},c={},r={},q=2", self.cols, self.rows), b"")?;
            }
        }
        Ok(())
    }

    /// Print the grid of placeholder cells that shows image `id`.
    fn print_placeholders(&self, out: &mut dyn Write, id: u32) -> Result<()> {
        let mut buf = String::new();
        for row in 0..self.rows as usize {
            buf.push_str("\x1b8");
            if row > 0 {
                buf.push_str(&format!("\x1b[{row}B"));
            }
            buf.push_str(&format!("\x1b[38;5;{id}m"));
            // The first cell says which row this is; the rest follow on
            // from the cell to their left.
            buf.push(PLACEHOLDER);
            buf.push(char::from_u32(DIACRITICS[row]).unwrap_or('\u{305}'));
            buf.push('\u{305}');
            for _ in 1..self.cols {
                buf.push(PLACEHOLDER);
            }
            buf.push_str("\x1b[39m");
        }
        buf.push_str("\x1b8");
        out.write_all(buf.as_bytes())?;
        Ok(())
    }

    fn frame_id(&self, i: usize) -> u32 {
        self.base_id.wrapping_add(i as u32)
    }
}

fn prepare(frame: &Frame, max_w_px: u32, max_h_px: u32) -> PreparedFrame {
    let src: RgbaImage = ImageBuffer::from_raw(frame.width, frame.height, frame.rgba.clone())
        .expect("rgba buffer matches dimensions");
    let aspect = frame.width as f32 / frame.height as f32;
    // Never upscale here: the terminal stretches the placement to `cols`
    // itself, so bigger pixels would only mean more data to upload.
    let mut new_w = max_w_px.min(frame.width);
    let mut new_h = (new_w as f32 / aspect).round() as u32;
    if new_h > max_h_px {
        new_h = max_h_px;
        new_w = (new_h as f32 * aspect).round() as u32;
    }
    let resized = image::imageops::resize(&src, new_w.max(1), new_h.max(1), FilterType::Triangle);
    PreparedFrame {
        rgba: resized.clone().into_raw(),
        w: resized.width(),
        h: resized.height(),
        delay: frame.delay,
    }
}

/// Reserve `count` consecutive non-zero u32 IDs. We pick a base using a cheap
/// hash of wall-clock time and round up to make sure the whole range stays
/// inside u32 without wrapping past 0.
fn alloc_id_range(count: u32) -> u32 {
    use std::time::SystemTime;
    let n = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u32)
        .unwrap_or(0xC0FE_BEEF);
    let base = (n.wrapping_mul(2654435761) | 1).max(1);
    if base.saturating_add(count) < base {
        // Would wrap past u32::MAX — restart low.
        1
    } else {
        base
    }
}

/// The character a terminal replaces with a piece of an image.
const PLACEHOLDER: char = '\u{10EEEE}';
/// Combining marks that number rows and columns of placeholder cells, from
/// Kitty's `rowcolumn-diacritics.txt`. As many rows as a logo ever needs.
const DIACRITICS: [u32; 64] = [
    0x0305, 0x030D, 0x030E, 0x0310, 0x0312, 0x033D, 0x033E, 0x033F, 0x0346, 0x034A, 0x034B,
    0x034C, 0x0350, 0x0351, 0x0352, 0x0357, 0x035B, 0x0363, 0x0364, 0x0365, 0x0366, 0x0367,
    0x0368, 0x0369, 0x036A, 0x036B, 0x036C, 0x036D, 0x036E, 0x036F, 0x0483, 0x0484, 0x0485,
    0x0486, 0x0487, 0x0592, 0x0593, 0x0594, 0x0595, 0x0597, 0x0598, 0x0599, 0x059C, 0x059D,
    0x059E, 0x059F, 0x05A0, 0x05A1, 0x05A8, 0x05A9, 0x05AB, 0x05AC, 0x05AF, 0x05C4, 0x0610,
    0x0611, 0x0612, 0x0613, 0x0614, 0x0615, 0x0616, 0x0617, 0x0657, 0x0658,
];
/// Image ids that fit an 8-bit colour, leaving 0 out.
const MAX_TMUX_FRAMES: usize = 200;

/// A run of `count` ids within 1..=255.
fn alloc_small_id_range(count: u32) -> u32 {
    let spare = 255u32.saturating_sub(count).max(1);
    1 + alloc_id_range(1) % spare
}

/// Send one graphics command: `ESC _ G <keys> ; <payload> ESC \`. Inside
/// tmux it goes wrapped in a passthrough sequence, escapes doubled.
fn command(out: &mut dyn Write, tmux: bool, keys: &str, payload: &[u8]) -> Result<()> {
    let (open, close): (&[u8], &[u8]) = if tmux {
        (b"\x1bPtmux;\x1b\x1b_G", b"\x1b\x1b\\\x1b\\")
    } else {
        (b"\x1b_G", b"\x1b\\")
    };
    out.write_all(open)?;
    out.write_all(keys.as_bytes())?;
    out.write_all(b";")?;
    out.write_all(payload)?;
    out.write_all(close)?;
    Ok(())
}

fn encode_png(frame: &PreparedFrame) -> Option<Vec<u8>> {
    use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
    use image::ImageEncoder;
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, PngFilter::Adaptive)
        .write_image(&frame.rgba, frame.w, frame.h, image::ExtendedColorType::Rgba8)
        .ok()?;
    Some(out)
}

fn transmit_data(out: &mut dyn Write, tmux: bool, id: u32, frame: &PreparedFrame) -> Result<()> {
    // a=t = transmit only, t=d = direct (base64 payload). Straight to the
    // terminal the pixels go as they are (f=32); through tmux's passthrough,
    // which is slow, they go as a PNG (f=100), many times smaller.
    let png = if tmux { encode_png(frame) } else { None };
    let format = match &png {
        Some(_) => "f=100".to_string(),
        None => format!("f=32,s={},v={}", frame.w, frame.h),
    };
    let payload = base64::engine::general_purpose::STANDARD.encode(png.as_deref().unwrap_or(&frame.rgba));
    let mut chunks = payload.as_bytes().chunks(4096).peekable();
    let mut first = true;
    while let Some(chunk) = chunks.next() {
        let more = if chunks.peek().is_some() { 1 } else { 0 };
        let keys = if first {
            format!("a=t,{format},t=d,i={id},q=2,m={more}")
        } else {
            format!("m={more},q=2")
        };
        first = false;
        command(out, tmux, &keys, chunk)?;
    }
    Ok(())
}

impl Renderer for KittyRenderer {
    fn render_frame(&mut self, out: &mut dyn Write, frame_idx: usize) -> Result<Duration> {
        if !self.uploaded {
            self.upload_all(out)?;
            self.uploaded = true;
        }

        let frame = &self.frames[frame_idx];
        let id = self.frame_id(frame_idx);

        if self.tmux {
            // Swapping frames is just reprinting the cells with another id.
            self.print_placeholders(out, id)?;
            self.prev_placed = Some(id);
            return Ok(frame.delay);
        }

        // Placements in Kitty are keyed on (image_id, placement_id) — different
        // image IDs with the same p=1 produce DIFFERENT placements, which
        // accumulate (= ghosting). The fix is to place the new frame first and
        // then remove the previous frame's placement, in that order, so the
        // screen is never blank between frames (= no flicker).
        write!(out, "\x1b8")?; // DECRC: back to top-left of image area
        write!(
            out,
            "\x1b_Ga=p,i={},p={},c={},C=1,q=2;\x1b\\",
            id, self.placement_id, self.cols
        )?;

        if let Some(prev) = self.prev_placed.replace(id) {
            if prev != id {
                // d=i deletes ALL placements of image `prev`, but keeps the
                // image data — so the next loop iteration can re-place it
                // without re-uploading the bytes.
                write!(out, "\x1b_Ga=d,d=i,i={},q=2;\x1b\\", prev)?;
            }
        }

        Ok(frame.delay)
    }

    fn frame_count(&self) -> usize {
        self.frames.len()
    }

    fn finish(&mut self, out: &mut dyn Write) -> Result<()> {
        if self.tmux {
            // The cells on screen still point at the last frame shown: keep
            // that image, drop the others.
            for i in 0..self.frames.len() {
                let id = self.frame_id(i);
                if self.prev_placed != Some(id) {
                    command(out, true, &format!("a=d,d=I,i={id},q=2"), b"")?;
                }
            }
            return Ok(());
        }
        // Delete every image we uploaded (and its placements) so nothing
        // lingers in the terminal's image store after we exit.
        for i in 0..self.frames.len() {
            let id = self.frame_id(i);
            write!(out, "\x1b_Ga=d,d=I,i={},q=2;\x1b\\", id)?;
        }
        Ok(())
    }
}
