//! On-disk cache of logos already encoded for the terminal, so a prompt
//! that runs livefetch does not pay for decoding, effects and encoding every
//! time. One file per combination of picture, processing and geometry.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::image::{Body, EncodedFrame, Picture};

const MAGIC: &[u8; 4] = b"LFC1";
/// Files kept; the least recently written go first.
const KEEP: usize = 12;
/// Bigger pictures than this are not worth keeping around.
const MAX_BYTES: usize = 48 << 20;
const MAX_FRAMES: usize = 400;

/// Where one cached logo lives, and what playing it by default means.
#[derive(Clone, Debug)]
pub struct Slot {
    path: PathBuf,
    /// The loop count the uncached run settled on.
    pub loops: Option<u32>,
}

fn dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
    };
    base.map(|b| b.join("livefetch"))
}

/// The slot for a logo described by `fingerprint`: everything that decides
/// what the encoded picture looks like.
pub fn slot(fingerprint: &str) -> Option<Slot> {
    // FNV-1a: stable across builds, unlike the standard hasher.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in fingerprint.bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    Some(Slot { path: dir()?.join(format!("{hash:016x}.logo")), loops: None })
}

/// What identifies a picture file: where it is and which version of it.
pub fn file_identity(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    let full = fs::canonicalize(path).ok()?;
    Some(format!("{}:{}:{}", full.display(), meta.len(), modified.as_nanos()))
}

pub fn load(slot: &Slot) -> Option<(Picture, Option<u32>)> {
    let mut bytes = Vec::new();
    fs::File::open(&slot.path).ok()?.read_to_end(&mut bytes).ok()?;
    let mut r = Reader { bytes: &bytes, at: 0 };
    if r.take(4)? != MAGIC {
        return None;
    }
    let aspect = f32::from_le_bytes(r.take(4)?.try_into().ok()?);
    let dominant = match r.take(4)? {
        [1, red, green, blue] => Some((*red, *green, *blue)),
        _ => None,
    };
    let loops = match r.u32()? {
        0 => None,
        n => Some(n - 1),
    };
    let has_alpha = r.take(1)?[0] == 1;
    let count = r.u32()? as usize;
    if count == 0 || count > MAX_FRAMES || !aspect.is_finite() || aspect <= 0.0 {
        return None;
    }
    let mut frames = Vec::with_capacity(count);
    for _ in 0..count {
        let delay = Duration::from_millis(r.u32()? as u64);
        let (width, height) = (r.u32()?, r.u32()?);
        let len = r.u32()? as usize;
        frames.push(EncodedFrame { delay, width, height, data: r.take(len)?.to_vec() });
    }
    // Anything left over means the file is not what we wrote.
    (r.at == bytes.len()).then_some((
        Picture { aspect, dominant, body: Body::Encoded { frames, has_alpha }, store: None },
        loops,
    ))
}

/// Write `frames` to the slot. Failures are silent: the cache is a favour,
/// not a requirement.
pub fn save(
    slot: &Slot,
    aspect: f32,
    dominant: Option<(u8, u8, u8)>,
    has_alpha: bool,
    frames: &[EncodedFrame],
) {
    let total: usize = frames.iter().map(|f| f.data.len()).sum();
    if frames.is_empty() || frames.len() > MAX_FRAMES || total > MAX_BYTES {
        return;
    }
    let Some(dir) = slot.path.parent() else {
        return;
    };
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let mut out = Vec::with_capacity(total + 64 + frames.len() * 16);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&aspect.to_le_bytes());
    out.extend_from_slice(&match dominant {
        Some((r, g, b)) => [1, r, g, b],
        None => [0; 4],
    });
    out.extend_from_slice(&slot.loops.map_or(0, |n| n.saturating_add(1)).to_le_bytes());
    out.push(has_alpha as u8);
    out.extend_from_slice(&(frames.len() as u32).to_le_bytes());
    for f in frames {
        out.extend_from_slice(&(f.delay.as_millis().min(u32::MAX as u128) as u32).to_le_bytes());
        out.extend_from_slice(&f.width.to_le_bytes());
        out.extend_from_slice(&f.height.to_le_bytes());
        out.extend_from_slice(&(f.data.len() as u32).to_le_bytes());
        out.extend_from_slice(&f.data);
    }
    // Write beside the target and rename, so a reader never sees half a file.
    let tmp = slot.path.with_extension(format!("tmp{}", std::process::id()));
    let written = fs::File::create(&tmp).and_then(|mut f| f.write_all(&out));
    if written.is_err() || fs::rename(&tmp, &slot.path).is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    prune(dir);
}

fn prune(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut logos: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "logo"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    logos.sort();
    let excess = logos.len().saturating_sub(KEEP);
    for (_, path) in logos.into_iter().take(excess) {
        let _ = fs::remove_file(path);
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let part = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(part)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_rejection_of_damaged_files() {
        let dir = std::env::temp_dir().join(format!("livefetch-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let slot = Slot { path: dir.join("a.logo"), loops: Some(2) };
        let frames = vec![
            EncodedFrame { delay: Duration::from_millis(40), width: 3, height: 2, data: vec![1, 2, 3] },
            EncodedFrame { delay: Duration::from_millis(90), width: 3, height: 2, data: vec![] },
        ];
        save(&slot, 1.5, Some((10, 20, 30)), true, &frames);

        let (picture, loops) = load(&slot).expect("what was saved loads");
        assert_eq!((picture.aspect, picture.dominant, loops), (1.5, Some((10, 20, 30)), Some(2)));
        let Body::Encoded { frames: got, has_alpha } = picture.body else {
            panic!("cached pictures are encoded");
        };
        assert!(has_alpha);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].delay, got[0].width, &got[0].data[..]), (Duration::from_millis(40), 3, &[1u8, 2, 3][..]));

        // Truncated or padded files are refused, not half-read.
        let bytes = fs::read(&slot.path).unwrap();
        fs::write(&slot.path, &bytes[..bytes.len() - 1]).unwrap();
        assert!(load(&slot).is_none());
        fs::write(&slot.path, [&bytes[..], &[0u8][..]].concat()).unwrap();
        assert!(load(&slot).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn different_descriptions_get_different_slots() {
        let (a, b) = (slot("arch|spin|34"), slot("arch|spin|35"));
        if let (Some(a), Some(b)) = (a, b) {
            assert_ne!(a.path, b.path);
        }
    }
}
