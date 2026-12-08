use sysinfo::{Disks, System};

use super::platform;

/// Catalog of every known module name and a one-line description, in the same
/// order they appear in the default layout. Keep this in sync with the match
/// arms in [`render`] — `--list-modules` reads from here.
pub const ALL_MODULES: &[(&str, &str)] = &[
    ("title", "user@hostname header"),
    ("separator", "divider line under the title"),
    ("os", "OS name + version + arch"),
    ("host", "hardware model (DMI / sysctl hw.model)"),
    ("kernel", "kernel name and version"),
    ("init", "init system (systemd, launchd, openrc…)"),
    ("uptime", "time since boot"),
    ("loadavg", "load averages 1/5/15"),
    ("packages", "installed package count per package manager"),
    ("shell", "current shell ($SHELL)"),
    ("terminal", "terminal program ($TERM_PROGRAM / $TERM)"),
    ("session", "session type (Wayland/X11/TTY) and compositor"),
    ("de", "desktop environment"),
    ("wm", "window manager"),
    ("resolution", "active display resolution per connector"),
    ("cpu", "CPU brand, cores, frequency"),
    ("cputemp", "CPU temperature from hwmon (Linux)"),
    ("gpu", "GPU model with kernel driver in brackets"),
    ("gpudriver", "GPU kernel driver (separate line)"),
    ("memory", "used/total RAM, percentage, bar"),
    ("swap", "used/total swap (hidden when no swap)"),
    ("disk", "per-mount used/total/percent"),
    ("localip", "primary IPv4 address + interface"),
    ("localip6", "primary IPv6 address + interface"),
    ("audio", "audio server (PipeWire/PulseAudio/CoreAudio)"),
    ("theme", "GTK theme + icons (Linux) / Light/Dark (macOS)"),
    ("battery", "charge % and AC/charging state"),
    ("locale", "$LC_ALL / $LANG"),
    ("clock", "local time, for `--live --refresh`"),
    ("break", "blank line spacer"),
    ("colors", "16-color palette swatches"),
];

#[derive(Clone, Debug)]
pub enum LineKind {
    Field {
        label: String,
        value: String,
        /// Set by custom modules; built-in labels have a default icon.
        icon: Option<String>,
    },
    Title(String),
    Separator(usize),
    Break,
    Colors,
}

#[derive(Clone, Debug)]
pub struct InfoLine {
    pub kind: LineKind,
}

impl InfoLine {
    pub fn field(label: impl Into<String>, value: impl Into<String>) -> Self {
        InfoLine {
            kind: LineKind::Field {
                label: label.into(),
                value: value.into(),
                icon: None,
            },
        }
    }
    pub fn with_icon(mut self, new: Option<String>) -> Self {
        if let LineKind::Field { icon, .. } = &mut self.kind {
            *icon = new;
        }
        self
    }
    pub fn title(s: impl Into<String>) -> Self {
        InfoLine { kind: LineKind::Title(s.into()) }
    }
    pub fn sep(n: usize) -> Self {
        InfoLine { kind: LineKind::Separator(n) }
    }
    pub fn br() -> Self {
        InfoLine { kind: LineKind::Break }
    }
    pub fn colors() -> Self {
        InfoLine { kind: LineKind::Colors }
    }
}

/// Per-collection cache so we don't refresh sysinfo for every module.
pub struct Ctx {
    pub sys: System,
    pub disks: Disks,
    /// Draw the usage bar next to memory / swap (hidden in live mode).
    pub bars: bool,
}

impl Ctx {
    pub fn new(bars: bool) -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_all();
        sys.refresh_memory();
        Ctx {
            sys,
            disks: Disks::new_with_refreshed_list(),
            bars,
        }
    }
}

/// A leading space plus a 10-cell usage bar, or nothing when bars are off.
fn bar(ctx: &Ctx, pct: f32) -> String {
    if !ctx.bars {
        return String::new();
    }
    let width = 10;
    let filled = ((pct / 100.0 * width as f32).round() as usize).min(width);
    let mut s = String::from(" ");
    for i in 0..width {
        s.push(if i < filled { '█' } else { '░' });
    }
    s
}

pub fn render(name: &str, ctx: &mut Ctx) -> Option<Vec<InfoLine>> {
    Some(match name {
        "title" => vec![title_line()],
        "separator" => vec![InfoLine::sep(title_width())],
        "os" => vec![InfoLine::field("OS", platform::os())],
        "host" => vec![InfoLine::field("Host", platform::host_model())],
        "kernel" => vec![InfoLine::field(
            "Kernel",
            format!(
                "{} {}",
                System::name().unwrap_or_else(|| "Unknown".into()),
                System::kernel_version().unwrap_or_else(|| "?".into())
            ),
        )],
        "uptime" => vec![InfoLine::field("Uptime", fmt_uptime(System::uptime()))],
        "packages" => {
            let pkgs = platform::packages();
            if pkgs.is_empty() {
                vec![]
            } else {
                vec![InfoLine::field("Packages", pkgs.join(", "))]
            }
        }
        "shell" => vec![InfoLine::field("Shell", platform::shell())],
        "terminal" => vec![InfoLine::field("Terminal", platform::terminal())],
        "de" => match platform::desktop_environment() {
            Some(de) => vec![InfoLine::field("DE", de)],
            None => vec![],
        },
        "wm" => match platform::window_manager() {
            Some(wm) => vec![InfoLine::field("WM", wm)],
            None => vec![],
        },
        "resolution" => match platform::resolution() {
            Some(r) => vec![InfoLine::field("Resolution", r)],
            None => vec![],
        },
        "cpu" => vec![InfoLine::field("CPU", cpu_line(ctx))],
        "gpu" => {
            let gpus = platform::gpus();
            gpus.into_iter().map(|g| InfoLine::field("GPU", g)).collect()
        }
        "memory" => vec![InfoLine::field("Memory", memory_line(ctx))],
        "swap" => match swap_line(ctx) {
            Some(s) => vec![InfoLine::field("Swap", s)],
            None => vec![],
        },
        "disk" => disk_lines(&ctx.disks),
        "battery" => match platform::battery() {
            Some(b) => vec![InfoLine::field("Battery", b)],
            None => vec![],
        },
        "locale" => vec![InfoLine::field("Locale", platform::locale())],
        "init" => match platform::init_system() {
            Some(v) => vec![InfoLine::field("Init", v)],
            None => vec![],
        },
        "loadavg" => match platform::load_average() {
            Some(v) => vec![InfoLine::field("Load", v)],
            None => vec![],
        },
        "cputemp" => match platform::cpu_temperature() {
            Some(v) => vec![InfoLine::field("CPU Temp", v)],
            None => vec![],
        },
        "gpudriver" => platform::gpu_drivers()
            .into_iter()
            .map(|d| InfoLine::field("GPU Driver", d))
            .collect(),
        "audio" => match platform::audio_server() {
            Some(v) => vec![InfoLine::field("Audio", v)],
            None => vec![],
        },
        "session" => match platform::session_type() {
            Some(v) => vec![InfoLine::field("Session", v)],
            None => vec![],
        },
        "localip" => match platform::local_ip() {
            Some(v) => vec![InfoLine::field("Local IP", v)],
            None => vec![],
        },
        "localip6" => match platform::local_ip6() {
            Some(v) => vec![InfoLine::field("Local IPv6", v)],
            None => vec![],
        },
        "theme" => match platform::theme() {
            Some(v) => vec![InfoLine::field("Theme", v)],
            None => vec![],
        },
        "clock" => match local_time() {
            Some(t) => vec![InfoLine::field("Time", t)],
            None => vec![],
        },
        "break" => vec![InfoLine::br()],
        "colors" => vec![InfoLine::colors()],
        _ => return None,
    })
}

fn title_line() -> InfoLine {
    InfoLine::title(format!("{}@{}", whoami::username(), whoami::fallible::hostname().unwrap_or_else(|_| "host".into())))
}

fn title_width() -> usize {
    let n = whoami::username().len() + 1 + whoami::fallible::hostname().unwrap_or_default().len();
    n.max(8)
}

/// Wall-clock time as HH:MM:SS.
fn local_time() -> Option<String> {
    #[cfg(unix)]
    {
        // SAFETY: `time` and `localtime_r` only write to the values passed in.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        let now = unsafe { libc::time(std::ptr::null_mut()) };
        if unsafe { libc::localtime_r(&now, &mut tm) }.is_null() {
            return None;
        }
        Some(format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec))
    }
    #[cfg(not(unix))]
    {
        None
    }
}

fn cpu_line(ctx: &Ctx) -> String {
    let cpu = ctx.sys.cpus().first();
    let mut brand = cpu.map(|c| c.brand().trim().to_string()).unwrap_or_default();
    #[cfg(target_os = "linux")]
    if brand.is_empty() {
        // ARM kernels give no model name, only numeric ids.
        brand = platform::arm_cpu_name().unwrap_or_default();
    }
    if brand.is_empty() {
        brand = std::env::consts::ARCH.to_string();
    }
    let count = ctx.sys.cpus().len();
    // Without cpufreq (virtual machines, some ARM boards) the reported value
    // is a placeholder of a few MHz, not a clock speed.
    let freq = cpu.map(|c| c.frequency()).filter(|f| *f >= 200).unwrap_or(0);
    if freq > 0 {
        format!("{} ({} cores @ {:.2} GHz)", brand.trim(), count, freq as f32 / 1000.0)
    } else {
        format!("{} ({} cores)", brand.trim(), count)
    }
}

fn memory_line(ctx: &Ctx) -> String {
    let used = ctx.sys.used_memory();
    let total = ctx.sys.total_memory();
    let pct = if total > 0 {
        (used as f64 / total as f64 * 100.0) as f32
    } else {
        0.0
    };
    format!(
        "{} / {} ({:>2.0}%){}",
        fmt_bytes(used),
        fmt_bytes(total),
        pct,
        bar(ctx, pct)
    )
}

fn swap_line(ctx: &Ctx) -> Option<String> {
    let total = ctx.sys.total_swap();
    if total == 0 {
        return None;
    }
    let used = ctx.sys.used_swap();
    let pct = (used as f64 / total as f64 * 100.0) as f32;
    Some(format!(
        "{} / {} ({:>2.0}%){}",
        fmt_bytes(used),
        fmt_bytes(total),
        pct,
        bar(ctx, pct)
    ))
}

fn disk_lines(disks: &Disks) -> Vec<InfoLine> {
    let mut out = Vec::new();
    for d in disks.iter() {
        // Skip pseudo-FS and snap/loop mounts.
        let mp = d.mount_point().to_string_lossy().to_string();
        let fs = d.file_system().to_string_lossy().to_lowercase();
        if fs.contains("squashfs") || fs.contains("devfs") || fs == "tmpfs" {
            continue;
        }
        if d.total_space() == 0 {
            continue;
        }
        let used = d.total_space() - d.available_space();
        let pct = (used as f64 / d.total_space() as f64 * 100.0) as u32;
        out.push(InfoLine::field(
            format!("Disk ({})", mp),
            format!(
                "{} / {} ({}%)",
                fmt_bytes(used),
                fmt_bytes(d.total_space()),
                pct
            ),
        ));
    }
    out
}

fn fmt_bytes(b: u64) -> String {
    const UNITS: &[&str] = &["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if v >= 100.0 || i == 0 {
        format!("{:.0} {}", v, UNITS[i])
    } else {
        format!("{:.2} {}", v, UNITS[i])
    }
}

fn fmt_uptime(secs: u64) -> String {
    let d = secs / 86_400;
    let h = (secs % 86_400) / 3600;
    let m = (secs % 3600) / 60;
    let mut parts = Vec::new();
    if d > 0 {
        parts.push(format!("{}d", d));
    }
    if h > 0 {
        parts.push(format!("{}h", h));
    }
    parts.push(format!("{}m", m));
    parts.join(" ")
}
