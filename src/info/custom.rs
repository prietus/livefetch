//! User-defined modules: a label and a shell command whose output becomes
//! the value. Commands start together before anything is rendered, so a slow
//! one costs its own time and not the sum of them all.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde::Deserialize;

/// One entry of the `custom` list in the config file.
#[derive(Debug, Clone, Deserialize)]
pub struct CustomModule {
    /// What to call it in `modules`.
    pub name: String,
    /// Shown before the value; the name when missing.
    pub label: Option<String>,
    /// Run with `sh -c` (`cmd /C` on Windows).
    pub command: String,
    /// Seconds to wait for it. Default 2.
    pub timeout: Option<f64>,
    /// Shown with `--icons` (any text; a Nerd Font glyph is the idea).
    pub icon: Option<String>,
}

impl CustomModule {
    pub fn label(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.name)
    }
}

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_LINES: usize = 8;
const MAX_LINE_CHARS: usize = 200;

/// A command that has been started and not yet collected.
pub struct Running {
    child: Option<Child>,
    output: Receiver<Vec<u8>>,
    deadline: Instant,
}

pub fn spawn(module: &CustomModule) -> Running {
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", &module.command]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", &module.command]);
        c
    };
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());

    let timeout = module
        .timeout
        .and_then(|s| Duration::try_from_secs_f64(s).ok())
        .unwrap_or(DEFAULT_TIMEOUT);
    let (tx, rx) = mpsc::channel();
    let mut child = cmd.spawn().ok();
    if let Some(mut stdout) = child.as_mut().and_then(|c| c.stdout.take()) {
        // Read on a thread: a pipe has no portable read timeout, and a
        // command that never closes its output must not hang livefetch.
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stdout.read_to_end(&mut buf);
            let _ = tx.send(buf);
        });
    }
    Running { child, output: rx, deadline: Instant::now() + timeout }
}

impl Running {
    /// The command's output as clean lines; empty when it failed, printed
    /// nothing, or ran out of time.
    pub fn finish(mut self) -> Vec<String> {
        let Some(mut child) = self.child.take() else {
            return Vec::new();
        };
        let wait = self.deadline.saturating_duration_since(Instant::now());
        let output = self.output.recv_timeout(wait).ok();
        let ok = match child.try_wait() {
            Ok(Some(status)) => status.success(),
            // Output closed but still running: give it a moment to exit.
            _ if output.is_some() => {
                std::thread::sleep(Duration::from_millis(20));
                matches!(child.try_wait(), Ok(Some(s)) if s.success())
            }
            _ => false,
        };
        if !matches!(child.try_wait(), Ok(Some(_))) {
            let _ = child.kill();
            let _ = child.wait();
        }
        match output {
            Some(bytes) if ok => clean_lines(&String::from_utf8_lossy(&bytes)),
            _ => Vec::new(),
        }
    }
}

/// Printable text only: escape sequences and control characters would break
/// the layout, so they are dropped. Blank lines go too.
fn clean_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| {
            let mut out = String::new();
            let mut chars = line.chars();
            while let Some(c) = chars.next() {
                match c {
                    '\x1b' => {
                        // CSI sequences end at a letter; anything else is
                        // a two-character escape.
                        if chars.next() == Some('[') {
                            for d in chars.by_ref() {
                                if d.is_ascii_alphabetic() {
                                    break;
                                }
                            }
                        }
                    }
                    '\t' => out.push(' '),
                    c if c.is_control() => {}
                    c => out.push(c),
                }
            }
            out.trim().chars().take(MAX_LINE_CHARS).collect::<String>()
        })
        .filter(|l| !l.is_empty())
        .take(MAX_LINES)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(command: &str, timeout: Option<f64>) -> CustomModule {
        CustomModule { name: "t".into(), label: None, command: command.into(), timeout, icon: None }
    }

    #[test]
    fn output_is_cleaned() {
        let got = clean_lines("\x1b[1;31m red\x1b[0m\ttab\r\n\n  \nsecond\x07\n");
        assert_eq!(got, vec!["red tab".to_string(), "second".to_string()]);
    }

    #[cfg(unix)]
    #[test]
    fn runs_commands_and_gives_up_on_slow_or_failing_ones() {
        assert_eq!(spawn(&module("echo hi; echo there", None)).finish(), vec!["hi", "there"]);
        assert!(spawn(&module("echo no; exit 3", None)).finish().is_empty());
        assert!(spawn(&module("true", None)).finish().is_empty());
        let started = Instant::now();
        assert!(spawn(&module("sleep 5; echo late", Some(0.2))).finish().is_empty());
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
