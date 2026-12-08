use std::io::Write;
use std::time::Duration;

use anyhow::Result;
use image::imageops::FilterType;
use image::{ImageBuffer, RgbaImage};

use crate::image::{EncodedFrame, Frame, ImageAsset};
use crate::terminal::CellSize;

use super::{Keep, Renderer};

/// Sixel has no notion of frames, so every tick re-sends the whole picture.
/// Frames are resized + encoded lazily (first time they are shown) and the
/// resulting escape sequence is cached, so a looping animation only pays the
/// encoding cost once per frame.
pub struct SixelRenderer {
    /// Source pixels; empty when the frames came encoded from the cache.
    frames: Vec<Frame>,
    delays: Vec<Duration>,
    encoded: Vec<Option<Vec<u8>>>,
    palette: Palette,
    keep: Option<Keep>,
    max_px: (u32, u32),
    cols: u16,
    rows: u16,
    /// Sixel can only leave pixels untouched, never clear them, so frames
    /// with transparency need the cells wiped before each repaint.
    has_alpha: bool,
}

impl SixelRenderer {
    /// `area_cells` is what gets wiped before a repaint, `fit_cells` the box
    /// the picture is scaled into.
    pub fn new(
        asset: ImageAsset,
        area_cells: (u16, u16),
        fit_cells: (u16, u16),
        cell: CellSize,
        keep: Option<Keep>,
    ) -> Self {
        let (cols, rows) = area_cells;
        let (cell_w, cell_h) = cell.cell_px.unwrap_or((8, 16));
        let max_px = (fit_cells.0 as u32 * cell_w as u32, fit_cells.1 as u32 * cell_h as u32);
        let colors = cell.sixel_colors.unwrap_or(256).clamp(2, 256) as usize;
        let has_alpha = asset
            .frames
            .iter()
            .any(|f| f.rgba.chunks_exact(4).any(|p| p[3] < 128));
        SixelRenderer {
            palette: Palette::build(&asset.frames, colors),
            encoded: vec![None; asset.frames.len()],
            delays: asset.frames.iter().map(|f| f.delay).collect(),
            frames: asset.frames,
            max_px,
            cols,
            rows,
            has_alpha,
            keep,
        }
    }

    pub fn from_encoded(frames: Vec<EncodedFrame>, has_alpha: bool, area_cells: (u16, u16)) -> Self {
        SixelRenderer {
            palette: Palette::build(&[], 2),
            delays: frames.iter().map(|f| f.delay).collect(),
            encoded: frames.into_iter().map(|f| Some(f.data)).collect(),
            frames: Vec::new(),
            max_px: (0, 0),
            cols: area_cells.0,
            rows: area_cells.1,
            has_alpha,
            keep: None,
        }
    }

    fn encode_frame(&mut self, idx: usize) {
        if self.encoded[idx].is_none() {
            if let Some(frame) = self.frames.get(idx) {
                let img = resize(frame, self.max_px);
                self.encoded[idx] = Some(encode(&img, &mut self.palette));
            }
        }
    }
}

impl Renderer for SixelRenderer {
    fn render_frame(&mut self, out: &mut dyn Write, frame_idx: usize) -> Result<Duration> {
        self.encode_frame(frame_idx);
        let data = self.encoded[frame_idx].as_deref().unwrap_or_default();

        // Synchronized update: terminals that support it (foot, recent xterm…)
        // present erase + repaint as one step, the rest ignore the sequence.
        out.write_all(b"\x1b[?2026h")?;
        if self.has_alpha {
            for row in 0..self.rows {
                out.write_all(b"\x1b8")?;
                if row > 0 {
                    write!(out, "\x1b[{}B", row)?;
                }
                write!(out, "\x1b[{}X", self.cols)?;
            }
        }
        out.write_all(b"\x1b8")?;
        out.write_all(data)?;
        out.write_all(b"\x1b[?2026l")?;
        Ok(self.delays[frame_idx])
    }

    fn frame_count(&self) -> usize {
        self.delays.len()
    }

    fn finish(&mut self, _out: &mut dyn Write) -> Result<()> {
        // Keep the whole animation for next time, encoding now whatever
        // was never shown.
        if let Some(keep) = self.keep.take() {
            for idx in 0..self.delays.len() {
                self.encode_frame(idx);
            }
            let frames: Vec<EncodedFrame> = self
                .encoded
                .iter()
                .zip(&self.delays)
                .filter_map(|(data, delay)| {
                    Some(EncodedFrame { delay: *delay, width: 0, height: 0, data: data.clone()? })
                })
                .collect();
            if frames.len() == self.delays.len() {
                keep.save(self.has_alpha, &frames);
            }
        }
        Ok(())
    }
}

fn resize(frame: &Frame, (max_w, max_h): (u32, u32)) -> RgbaImage {
    let src: RgbaImage = ImageBuffer::from_raw(frame.width, frame.height, frame.rgba.clone())
        .expect("rgba buffer matches dimensions");
    let aspect = frame.width as f32 / frame.height as f32;
    let mut w = max_w;
    let mut h = (w as f32 / aspect).round() as u32;
    if h > max_h {
        h = max_h;
        w = (h as f32 * aspect).round() as u32;
    }
    image::imageops::resize(&src, w.max(1), h.max(1), FilterType::Triangle)
}

/// Encode one RGBA image as a complete sixel DCS sequence.
fn encode(img: &RgbaImage, palette: &mut Palette) -> Vec<u8> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let n = palette.colors.len();

    // Palette index per pixel; `None` = transparent (left unpainted).
    let indexed: Vec<Option<u8>> = img
        .pixels()
        .map(|p| (p.0[3] >= 128).then(|| palette.index_of(p.0[0], p.0[1], p.0[2])))
        .collect();

    let mut out = Vec::with_capacity(w * h / 2);
    // P2=1: pixels we don't paint keep whatever is underneath (transparency).
    // The raster attributes declare a 1:1 pixel aspect and the image size.
    write!(out, "\x1bP0;1;0q\"1;1;{w};{h}").unwrap();
    for (i, c) in palette.colors.iter().enumerate() {
        let pct = |v: u8| (v as u32 * 100 + 127) / 255;
        write!(out, "#{};2;{};{};{}", i, pct(c[0]), pct(c[1]), pct(c[2])).unwrap();
    }

    // One band = 6 pixel rows. For each colour used in the band we emit a row
    // of sixels (bit k set = pixel in row k painted), then `$` to rewind.
    let mut bits = vec![0u8; n * w];
    let mut used = vec![false; n];
    for band in 0..h.div_ceil(6) {
        bits.fill(0);
        used.fill(false);
        for k in 0..6 {
            let y = band * 6 + k;
            if y >= h {
                break;
            }
            for x in 0..w {
                if let Some(c) = indexed[y * w + x] {
                    bits[c as usize * w + x] |= 1 << k;
                    used[c as usize] = true;
                }
            }
        }
        let mut first = true;
        for c in (0..n).filter(|&c| used[c]) {
            if !first {
                out.push(b'$');
            }
            first = false;
            write!(out, "#{c}").unwrap();
            let row = &bits[c * w..(c + 1) * w];
            // Trailing empty sixels are implicit.
            let end = row.iter().rposition(|&b| b != 0).map_or(0, |p| p + 1);
            let mut x = 0;
            while x < end {
                let run = row[x..end].iter().take_while(|&&b| b == row[x]).count();
                let ch = 63 + row[x];
                if run > 3 {
                    write!(out, "!{run}").unwrap();
                    out.push(ch);
                } else {
                    out.extend(std::iter::repeat(ch).take(run));
                }
                x += run;
            }
        }
        out.push(b'-');
    }
    out.extend_from_slice(b"\x1b\\");
    out
}

/// A fixed palette shared by every frame of the animation (so colours don't
/// shimmer between frames), built with median cut.
struct Palette {
    colors: Vec<[u8; 3]>,
    /// Nearest-colour cache keyed by 5-bit-per-channel RGB; `u16::MAX` = unset.
    cache: Vec<u16>,
}

impl Palette {
    fn build(frames: &[Frame], max_colors: usize) -> Self {
        // Sample ~100k opaque pixels spread over all frames.
        let total: usize = frames.iter().map(|f| f.rgba.len() / 4).sum();
        let step = (total / 100_000).max(1);
        let mut samples: Vec<[u8; 3]> = frames
            .iter()
            .flat_map(|f| f.rgba.chunks_exact(4))
            .step_by(step)
            .filter(|p| p[3] >= 128)
            .map(|p| [p[0], p[1], p[2]])
            .collect();
        if samples.is_empty() {
            samples.push([0, 0, 0]);
        }

        // Median cut: repeatedly split the box with the widest channel range.
        let mut boxes: Vec<&mut [[u8; 3]]> = vec![&mut samples[..]];
        while boxes.len() < max_colors {
            let Some((i, ch, _)) = boxes
                .iter()
                .enumerate()
                .filter(|(_, b)| b.len() > 1)
                .map(|(i, b)| {
                    let (ch, range) = widest_channel(b);
                    (i, ch, range)
                })
                .filter(|&(_, _, range)| range > 0)
                .max_by_key(|&(_, _, range)| range)
            else {
                break;
            };
            let b = boxes.swap_remove(i);
            b.sort_unstable_by_key(|p| p[ch]);
            // Split between two different values so identical colours stay together.
            let mid = b.len() / 2;
            let v = b[mid][ch];
            let cut = if b[0][ch] < v {
                b.partition_point(|p| p[ch] < v)
            } else {
                b.partition_point(|p| p[ch] <= v)
            };
            let (lo, hi) = b.split_at_mut(cut);
            boxes.push(lo);
            boxes.push(hi);
        }

        let colors = boxes
            .iter()
            .map(|b| {
                let mut sum = [0u64; 3];
                for p in b.iter() {
                    for c in 0..3 {
                        sum[c] += p[c] as u64;
                    }
                }
                let n = b.len() as u64;
                [(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8]
            })
            .collect();
        Palette { colors, cache: vec![u16::MAX; 1 << 15] }
    }

    fn index_of(&mut self, r: u8, g: u8, b: u8) -> u8 {
        let key = ((r as usize >> 3) << 10) | ((g as usize >> 3) << 5) | (b as usize >> 3);
        if self.cache[key] == u16::MAX {
            let dist = |c: &[u8; 3]| {
                let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
                d(c[0], r) + d(c[1], g) + d(c[2], b)
            };
            let best = (0..self.colors.len())
                .min_by_key(|&i| dist(&self.colors[i]))
                .unwrap_or(0);
            self.cache[key] = best as u16;
        }
        self.cache[key] as u8
    }
}

fn widest_channel(pixels: &[[u8; 3]]) -> (usize, u8) {
    (0..3)
        .map(|ch| {
            let (lo, hi) = pixels
                .iter()
                .fold((255u8, 0u8), |(lo, hi), p| (lo.min(p[ch]), hi.max(p[ch])));
            (ch, hi - lo)
        })
        .max_by_key(|&(_, range)| range)
        .unwrap()
}
