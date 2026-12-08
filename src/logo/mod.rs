// ASCII distro logos. Adapted from neofetch (https://github.com/dylanaraps/neofetch),
// Copyright (c) 2015-2024 Dylan Araps, MIT licensed. See THIRD-PARTY-LICENSES at the
// repository root for the full notice.
//
// Neofetch stores each logo as a shell heredoc with `${c1}` / `${c2}` placeholders
// and a separate `set_colors` call. Here every line is already concrete: ANSI escapes
// inline, reset at end of line, `width` precomputed (printable chars only). Lookup is
// by os-release ID (or platform on macOS / Windows / the BSDs); explicit names are
// matched case-insensitively.
//
// A logo *name* can be backed by up to three things, tried in this order: a
// picture the user dropped in their logos folder ([`user_file`]), a built-in
// image logo ([`emblem`]) and the ASCII art in this module ([`ascii`]). The
// three sets are independent: plenty of distros have an emblem but no ASCII
// art, in which case the generic `tux` penguin stands in.

mod data;
pub mod emblem;
pub use emblem::LogoShape;

use std::path::PathBuf;

use data::*;

/// What to show when the user gives no `--image`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum LogoStyle {
    /// Image logo on terminals with real graphics (Kitty, iTerm2, sixel),
    /// ASCII art everywhere else.
    Auto,
    /// Always the image logo (drawn with half-blocks if need be).
    Image,
    /// Always the ASCII art.
    Ascii,
}

impl LogoStyle {
    pub fn parse(s: &str) -> anyhow::Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(LogoStyle::Auto),
            "image" => Ok(LogoStyle::Image),
            "ascii" => Ok(LogoStyle::Ascii),
            _ => Err(anyhow::anyhow!("logo style expects auto|image|ascii")),
        }
    }
}

pub struct Logo {
    pub name: &'static str,
    pub width: u16,
    pub lines: &'static [&'static str],
}

impl Logo {
    pub fn height(&self) -> u16 {
        self.lines.len() as u16
    }
}

pub static ALL: &[&Logo] = &[
    &ARCH, &UBUNTU, &DEBIAN, &FEDORA, &MINT, &POP, &MANJARO, &OPENSUSE, &ALPINE,
    &NIXOS, &ENDEAVOUROS, &ARTIX, &GENTOO, &VOID, &KALI, &MACOS, &WINDOWS, &TUX,
    &SLACKWARE,
];

/// Logo names to try, best match first, for the `--logo` setting: nothing
/// for `none`, the running system's identifiers for `auto`, otherwise the
/// given name.
pub fn candidates(setting: &str) -> Vec<String> {
    let n = setting.trim().to_lowercase();
    match n.as_str() {
        "none" => Vec::new(),
        "" | "auto" => system_ids().iter().map(|id| canonical(id)).collect(),
        _ => vec![canonical(&n)],
    }
}

/// Fold the spellings people (and os-release files) use into our names.
pub fn canonical(name: &str) -> String {
    let n = name.trim().to_lowercase();
    match n.as_str() {
        "arch_linux" | "archlinux" | "archarm" => "arch",
        "ubuntu_linux" => "ubuntu",
        "linuxmint" => "mint",
        "pop_os" | "pop!_os" | "popos" => "pop",
        "opensuse-tumbleweed" | "opensuse-leap" | "suse" | "tumbleweed" | "sles" => "opensuse",
        "manjarolinux" | "manjaro-arm" => "manjaro",
        "endeavour" => "endeavouros",
        "darwin" | "mac" | "osx" => "macos",
        "win" | "win32" | "windows10" | "windows11" => "windows",
        "linux" | "penguin" => "tux",
        "redhat" | "red-hat" => "rhel",
        "raspberrypi" | "raspberry-pi" | "raspberry" | "rpi" => "raspbian",
        "alma" => "almalinux",
        "rockylinux" => "rocky",
        "elementaryos" => "elementary",
        "kdeneon" | "kde-neon" => "neon",
        "mxlinux" => "mx",
        "parrotos" => "parrot",
        "qubesos" => "qubes",
        "zorinos" => "zorin",
        _ => return n,
    }
    .to_string()
}

/// The ASCII art for an exact logo name.
pub fn ascii(name: &str) -> Option<&'static Logo> {
    ALL.iter().find(|l| l.name == name).copied()
}

/// The ASCII art to show for a list of candidates: the first that has any,
/// or the penguin when there are candidates but none has art of its own.
pub fn ascii_for(names: &[String]) -> Option<&'static Logo> {
    names.iter().find_map(|n| ascii(n)).or_else(|| (!names.is_empty()).then_some(&TUX))
}

/// Every logo name livefetch knows, with what backs it.
pub fn catalogue() -> Vec<(&'static str, bool, bool)> {
    let mut names: Vec<&'static str> = ALL.iter().map(|l| l.name).collect();
    names.extend(emblem::names().filter(|n| ascii(n).is_none()));
    names.sort_unstable();
    names
        .into_iter()
        .map(|n| (n, emblem::names().any(|e| e == n), ascii(n).is_some()))
        .collect()
}

/// Folder where the user can drop their own logos: `<name>.gif`, `.webp`,
/// `.png`, `.jpg` or `.jpeg`, named like the logo they replace.
pub fn user_dir() -> Option<PathBuf> {
    crate::config::config_dir().map(|d| d.join("logos"))
}

/// The user's own picture for the first candidate that has one.
pub fn user_file(names: &[String]) -> Option<PathBuf> {
    let dir = user_dir()?;
    names.iter().find_map(|name| {
        ["gif", "webp", "png", "jpg", "jpeg"]
            .iter()
            .map(|ext| dir.join(format!("{name}.{ext}")))
            .find(|p| p.is_file())
    })
}

/// Identifiers of the running system, most specific first, always ending in
/// a name we have a logo for.
fn system_ids() -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    if cfg!(target_os = "macos") {
        ids.push("macos".into());
    } else if cfg!(target_os = "windows") {
        ids.push("windows".into());
    } else {
        // Linux, and the BSDs when they ship an os-release.
        ids.extend(os_release_ids());
        if cfg!(target_os = "freebsd") {
            ids.push("freebsd".into());
        } else if cfg!(target_os = "openbsd") {
            ids.push("openbsd".into());
        }
        ids.push("tux".into());
    }
    ids
}

/// `ID` followed by the `ID_LIKE` entries of /etc/os-release.
fn os_release_ids() -> Vec<String> {
    let txt = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    parse_os_release(&txt)
}

fn parse_os_release(txt: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for line in txt.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim().trim_matches(|c| c == '"' || c == '\'').to_string();
        if k == "ID" {
            ids.insert(0, v);
        } else if k == "ID_LIKE" {
            for piece in v.split_whitespace() {
                ids.push(piece.to_string());
            }
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_follow_the_setting() {
        assert!(candidates("none").is_empty());
        assert_eq!(candidates("ArchLinux"), ["arch"]);
        assert_eq!(candidates("rocky"), ["rocky"]);
        assert!(!candidates("auto").is_empty());
    }

    #[test]
    fn os_release_puts_id_before_id_like() {
        let ids = parse_os_release("NAME=x\nID_LIKE=\"arch linux\"\nID=endeavouros\n");
        assert_eq!(ids, ["endeavouros", "arch", "linux"]);
    }

    #[test]
    fn ascii_falls_back_to_the_penguin() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(ascii_for(&names(&["rocky", "fedora"])).unwrap().name, "fedora");
        assert_eq!(ascii_for(&names(&["rocky"])).unwrap().name, "tux");
        assert!(ascii_for(&[]).is_none());
    }

    #[test]
    fn catalogue_covers_both_kinds() {
        let cat = catalogue();
        assert!(cat.contains(&("arch", true, true)));
        assert!(cat.contains(&("rocky", true, false)));
        assert!(cat.windows(2).all(|w| w[0].0 < w[1].0));
    }
}
