//! Keyboard handling while an animation plays.

use std::time::Duration;

/// While this is alive the terminal neither echoes what is typed nor waits
/// for Enter, so a key press can be noticed at once and doesn't scribble over
/// the picture. Signals (Ctrl-C) keep working. The previous mode is restored
/// on drop.
///
/// Nothing is ever *read*: the keys stay queued for whoever reads the
/// terminal next (the shell), unless [`QuietInput::discard`] is called.
pub struct QuietInput {
    #[cfg(unix)]
    original: Option<libc::termios>,
}

impl QuietInput {
    #[cfg(unix)]
    pub fn enable() -> Self {
        let fd = libc::STDIN_FILENO;
        let original = unsafe {
            let mut t: libc::termios = std::mem::zeroed();
            if libc::isatty(fd) == 1 && libc::tcgetattr(fd, &mut t) == 0 {
                let mut quiet = t;
                quiet.c_lflag &= !(libc::ECHO | libc::ICANON);
                (libc::tcsetattr(fd, libc::TCSANOW, &quiet) == 0).then_some(t)
            } else {
                None
            }
        };
        QuietInput { original }
    }

    #[cfg(not(unix))]
    pub fn enable() -> Self {
        QuietInput {}
    }

    /// Wait up to `timeout`; true as soon as a key is waiting to be read.
    /// Returns early (false) when a signal arrives.
    #[cfg(unix)]
    pub fn key_pressed(&self, timeout: Duration) -> bool {
        if self.original.is_none() {
            std::thread::sleep(timeout);
            return false;
        }
        let mut pfd = libc::pollfd { fd: libc::STDIN_FILENO, events: libc::POLLIN, revents: 0 };
        let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
        let ready = unsafe { libc::poll(&mut pfd, 1, ms) };
        ready > 0 && pfd.revents & libc::POLLIN != 0
    }

    #[cfg(not(unix))]
    pub fn key_pressed(&self, timeout: Duration) -> bool {
        std::thread::sleep(timeout);
        false
    }

    /// Throw away whatever was typed so far.
    pub fn discard(&self) {
        #[cfg(unix)]
        if self.original.is_some() {
            unsafe {
                libc::tcflush(libc::STDIN_FILENO, libc::TCIFLUSH);
            }
        }
    }
}

impl Drop for QuietInput {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(t) = self.original {
            unsafe {
                libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &t);
            }
        }
    }
}
