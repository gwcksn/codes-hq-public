//! Omarchy's light/dark mode, for the office theme's Auto (D20).
//!
//! `omarchy-theme-set` builds the next theme beside the current one, moves
//! it to `~/.local/state/omarchy/current/theme` and then rewrites
//! `theme.generation`. Its `colors.toml` says `mode = "dark"` or `"light"`.

use crate::theme::Look;
use notify::{RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

/// `~/.local/state/omarchy/current`.
pub fn current_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(Path::new(&home).join(".local/state/omarchy/current"))
}

/// The look a `colors.toml` asks for: light is Evening, anything else Night.
pub fn parse_mode(colors_toml: &str) -> Look {
    let light = colors_toml.lines().any(|l| {
        let l = l.trim();
        l.strip_prefix("mode")
            .map(|r| r.trim_start())
            .and_then(|r| r.strip_prefix('='))
            .is_some_and(|v| v.trim().trim_matches('"').trim_matches('\'').eq_ignore_ascii_case("light"))
    });
    if light { Look::Evening } else { Look::Night }
}

/// Omarchy's look now. No Omarchy, or no mode: Night, like the terminal.
pub fn read(dir: &Path) -> Look {
    std::fs::read_to_string(dir.join("theme/colors.toml")).map_or(Look::Night, |t| parse_mode(&t))
}

/// Keep this alive: dropping it stops the watching.
pub struct ModeWatcher {
    _watcher: notify::RecommendedWatcher,
}

impl ModeWatcher {
    /// Sends Omarchy's look whenever it changes. Reading happens on its own
    /// thread, a moment after the last file event, when the swap is done.
    pub fn start(dir: PathBuf, now: Look) -> notify::Result<(Self, Receiver<Look>)> {
        let (ping_tx, ping_rx) = mpsc::channel::<()>();
        let (out_tx, out_rx) = mpsc::channel();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if res.is_ok() {
                let _ = ping_tx.send(());
            }
        })?;
        watcher.watch(&dir, RecursiveMode::NonRecursive)?;
        std::thread::Builder::new().name("omarchy-mode".into()).spawn(move || {
            let mut last = now;
            while ping_rx.recv().is_ok() {
                // Wait until the burst of events from one theme change is over.
                while ping_rx.recv_timeout(Duration::from_millis(250)).is_ok() {}
                let look = read(&dir);
                if look != last {
                    last = look;
                    if out_tx.send(look).is_err() {
                        break;
                    }
                }
            }
        })?;
        Ok((Self { _watcher: watcher }, out_rx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("codes-hq-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn modes() {
        assert_eq!(parse_mode("mode = \"light\"\naccent = \"#fff\""), Look::Evening);
        assert_eq!(parse_mode("mode = \"dark\""), Look::Night);
        assert_eq!(parse_mode("  mode='Light'"), Look::Evening);
        assert_eq!(parse_mode("accent = \"#000\""), Look::Night);
        // Not fooled by other keys that start with "mode".
        assert_eq!(parse_mode("modes = \"light\""), Look::Night);
    }

    #[test]
    fn missing_omarchy_is_night() {
        assert_eq!(read(&temp_dir("omarchy-none")), Look::Night);
        let dir = temp_dir("omarchy-light");
        std::fs::create_dir_all(dir.join("theme")).unwrap();
        std::fs::write(dir.join("theme/colors.toml"), "mode = \"light\"\n").unwrap();
        assert_eq!(read(&dir), Look::Evening);
    }
}
