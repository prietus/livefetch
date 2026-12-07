use std::io::{self, Write};
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub struct CellSize {
    pub cols: u16,
    #[allow(dead_code)]
    pub rows: u16,
    /// Pixel size of a single cell, if the terminal told us.
    pub cell_px: Option<(u16, u16)>,
    /// The terminal lists sixel graphics in its device attributes.
    pub sixel: bool,
    /// Number of sixel colour registers, if the terminal reported it.
    pub sixel_colors: Option<u32>,
}

pub fn cell_pixel_size() -> CellSize {
    let (cols, rows) = crossterm::terminal::size().unwrap_or((80, 24));
    let reply = query_terminal().unwrap_or_default();
    let cell_px = reply.cell_px.or_else(|| winsize_cell_px(cols, rows));
    CellSize {
        cols,
        rows,
        cell_px,
        sixel: reply.sixel,
        sixel_colors: reply.sixel_colors,
    }
}

/// Some terminals (foot under fractional scaling, for one) open with a
/// provisional font size and correct it a few tens of milliseconds later. A
/// picture sized in pixels from the first answer then comes out too big.
///
/// If the terminal was created a moment ago, give it a chance to settle: wait
/// (at most until it is `YOUNG` old) for its size to change and measure again.
/// Costs nothing on a terminal that has been open for a while.
#[cfg(unix)]
pub fn wait_until_settled(first: CellSize) -> CellSize {
    use std::time::Instant;
    const YOUNG: Duration = Duration::from_millis(150);

    let Some(age) = tty_age().filter(|age| *age < YOUNG) else {
        return first;
    };
    let Some(initial) = raw_winsize() else {
        return first;
    };
    let deadline = Instant::now() + (YOUNG - age);
    while Instant::now() < deadline {
        if raw_winsize() != Some(initial) {
            // Let the terminal finish reconfiguring before asking again.
            std::thread::sleep(Duration::from_millis(5));
            return cell_pixel_size();
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    first
}

#[cfg(not(unix))]
pub fn wait_until_settled(first: CellSize) -> CellSize {
    first
}

/// Time since the terminal device behind stdin was created.
#[cfg(unix)]
fn tty_age() -> Option<Duration> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let created = unsafe {
        let mut st: libc::stat = std::mem::zeroed();
        if libc::isatty(libc::STDIN_FILENO) != 1 || libc::fstat(libc::STDIN_FILENO, &mut st) != 0 {
            return None;
        }
        // A pty's status-change time is set when it is created and only
        // moves again if someone changes its owner or mode.
        Duration::new(st.st_ctime as u64, st.st_ctime_nsec as u32)
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    now.checked_sub(created)
}

/// (rows, cols, width px, height px) straight from the kernel.
#[cfg(unix)]
fn raw_winsize() -> Option<(u16, u16, u16, u16)> {
    unsafe {
        let mut ws: libc::winsize = std::mem::zeroed();
        (libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut ws) == 0)
            .then_some((ws.ws_row, ws.ws_col, ws.ws_xpixel, ws.ws_ypixel))
    }
}

#[derive(Default, Debug, PartialEq)]
struct Reply {
    cell_px: Option<(u16, u16)>,
    sixel: bool,
    sixel_colors: Option<u32>,
}

/// One round-trip asking for the cell pixel size (`CSI 16 t`), the number of
/// sixel colour registers (XTSMGRAPHICS) and the device attributes (DA1).
/// Practically every terminal answers DA1, and it is sent last, so its reply
/// marks the end: terminals that ignore the first two don't cost a timeout.
fn query_terminal() -> Option<Reply> {
    // Both ends must be the terminal: we write the query to stdout and read
    // the answer from stdin. Otherwise the reply would be left unread and
    // show up as garbage at the prompt.
    use crossterm::tty::IsTty;
    if !io::stdout().is_tty() || !io::stdin().is_tty() {
        return None;
    }
    let _raw = RawGuard::enable().ok()?;
    let mut out = io::stdout();
    out.write_all(b"\x1b[16t\x1b[?1;1;0S\x1b[c").ok()?;
    out.flush().ok()?;
    let resp = read_response(Duration::from_millis(150))?;
    Some(parse_reply(&resp))
}

fn parse_reply(buf: &[u8]) -> Reply {
    let mut reply = Reply::default();
    let s = String::from_utf8_lossy(buf);
    for seq in s.split("\x1b[").skip(1) {
        let Some(end) = seq.find(|c: char| ('@'..='~').contains(&c)) else {
            continue;
        };
        let params: Vec<&str> = seq[..end].split(';').collect();
        match (&seq[end..end + 1], params.as_slice()) {
            // CSI 6 ; <H> ; <W> t
            ("t", ["6", h, w]) => {
                if let (Ok(h), Ok(w)) = (h.parse::<u16>(), w.parse::<u16>()) {
                    if w > 0 && h > 0 {
                        reply.cell_px = Some((w, h));
                    }
                }
            }
            // CSI ? 1 ; 0 ; <N> S
            ("S", ["?1", "0", n]) => reply.sixel_colors = n.parse().ok(),
            // CSI ? <class> ; <attr> ; … c  — attribute 4 is sixel.
            ("c", [first, rest @ ..]) if first.starts_with('?') => {
                reply.sixel = rest.contains(&"4");
            }
            _ => {}
        }
    }
    reply
}

/// Fallback for terminals that don't answer `CSI 16 t` but do fill in the
/// pixel fields of the window size (xterm with window ops disabled, …).
fn winsize_cell_px(cols: u16, rows: u16) -> Option<(u16, u16)> {
    let ws = crossterm::terminal::window_size().ok()?;
    if ws.width == 0 || ws.height == 0 || cols == 0 || rows == 0 {
        return None;
    }
    Some((ws.width / cols, ws.height / rows))
}

#[cfg(unix)]
fn read_response(timeout: Duration) -> Option<Vec<u8>> {
    use std::os::unix::io::AsRawFd;
    use std::time::Instant;

    let fd = io::stdin().as_raw_fd();
    let deadline = Instant::now() + timeout;
    let mut buf = Vec::with_capacity(64);

    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let timeout_ms = remaining.as_millis().min(i32::MAX as u128) as i32;
        let ret = unsafe { libc::poll(&mut pfd as *mut _, 1, timeout_ms) };
        if ret < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        if ret == 0 {
            break;
        }
        if pfd.revents & libc::POLLIN == 0 {
            break;
        }
        let mut chunk = [0u8; 64];
        let n = unsafe {
            libc::read(
                fd,
                chunk.as_mut_ptr() as *mut libc::c_void,
                chunk.len(),
            )
        };
        if n <= 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n as usize]);
        // The DA1 reply (`CSI ? … c`) is the last one. Bail as soon as we see it.
        if buf.contains(&b'c') {
            return Some(buf);
        }
    }
    if buf.is_empty() {
        None
    } else {
        Some(buf)
    }
}

#[cfg(not(unix))]
fn read_response(_: Duration) -> Option<Vec<u8>> {
    // Windows path: deferred. Terminal sizing falls back to (8, 16) which is
    // close enough for Windows Terminal's default font.
    None
}

struct RawGuard;

impl RawGuard {
    fn enable() -> io::Result<Self> {
        crossterm::terminal::enable_raw_mode()?;
        Ok(Self)
    }
}

impl Drop for RawGuard {
    fn drop(&mut self) {
        let _ = crossterm::terminal::disable_raw_mode();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_reply() {
        let r = parse_reply(b"\x1b[6;20;10t\x1b[?1;0;1024S\x1b[?62;4;22;28c");
        assert_eq!(
            r,
            Reply { cell_px: Some((10, 20)), sixel: true, sixel_colors: Some(1024) }
        );
    }

    #[test]
    fn parses_da1_only() {
        assert_eq!(parse_reply(b"\x1b[?62;22c"), Reply::default());
        assert!(parse_reply(b"\x1b[?4c").cell_px.is_none());
        assert!(!parse_reply(b"\x1b[?4c").sixel);
        assert!(parse_reply(b"\x1b[?1;2;4c").sixel);
    }
}
