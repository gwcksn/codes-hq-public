//! Alert sounds (D26), from the desktop's freedesktop sound theme (macOS:
//! the system sounds, through `afplay`). One
//! background thread plays them one at a time, so the UI thread never waits
//! and alerts that arrive together make one sound, the most urgent one.

use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::OnceLock;
use std::time::Duration;

/// What happened. Later variants are more urgent and win when several
/// arrive together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sound {
    /// An agent finished.
    Done,
    /// A command at a desk stopped with an error (D19).
    Stopped,
    /// An agent is waiting on you.
    NeedsYou,
}

impl Sound {
    /// The freedesktop sound theme's name for it.
    #[cfg(not(target_os = "macos"))]
    fn theme_name(self) -> &'static str {
        match self {
            Sound::Done => "complete",
            Sound::Stopped => "dialog-error",
            Sound::NeedsYou => "message-new-instant",
        }
    }

    /// The macOS system sound for it, in /System/Library/Sounds.
    #[cfg(target_os = "macos")]
    fn theme_name(self) -> &'static str {
        match self {
            Sound::Done => "Glass",
            Sound::Stopped => "Basso",
            Sound::NeedsYou => "Ping",
        }
    }
}

/// How long to wait for more alerts before playing one sound for them all.
const GATHER: Duration = Duration::from_millis(250);

/// Queues a sound. Returns at once.
pub fn play(sound: Sound) {
    // Started on first use; the thread lives as long as the app.
    static TX: OnceLock<Sender<Sound>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().name("sound".into()).spawn(move || player(rx)).ok();
        tx
    });
    let _ = tx.send(sound);
}

fn player(rx: Receiver<Sound>) {
    while let Ok(first) = rx.recv() {
        let mut loudest = first;
        while let Ok(more) = rx.recv_timeout(GATHER) {
            loudest = loudest.max(more);
        }
        // Blocks until the sound ends, so alerts during it are gathered next.
        run(loudest.theme_name());
    }
}

/// `canberra-gtk-play` follows the sound theme; `pw-play` with the
/// freedesktop file is the fallback.
#[cfg(not(target_os = "macos"))]
fn run(name: &str) {
    let quiet = |mut c: Command| c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let mut canberra = Command::new("canberra-gtk-play");
    canberra.args(["-i", name, "-d", "Codes HQ"]);
    if quiet(canberra).is_ok_and(|s| s.success()) {
        return;
    }
    let mut pw = Command::new("pw-play");
    pw.arg(format!("/usr/share/sounds/freedesktop/stereo/{name}.oga"));
    if !quiet(pw).is_ok_and(|s| s.success()) {
        static WARNED: AtomicBool = AtomicBool::new(false);
        if !WARNED.swap(true, Ordering::Relaxed) {
            log::warn!("no alert sound: install libcanberra or pipewire, and sound-theme-freedesktop");
        }
    }
}

#[cfg(target_os = "macos")]
fn run(name: &str) {
    let played = Command::new("afplay")
        .arg(format!("/System/Library/Sounds/{name}.aiff"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if !played.is_ok_and(|s| s.success()) {
        static WARNED: AtomicBool = AtomicBool::new(false);
        if !WARNED.swap(true, Ordering::Relaxed) {
            log::warn!("no alert sound: afplay couldn't play {name}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_you_wins_over_the_rest() {
        assert_eq!([Sound::Done, Sound::NeedsYou, Sound::Stopped].into_iter().max(), Some(Sound::NeedsYou));
        assert_eq!(Sound::Done.max(Sound::Stopped), Sound::Stopped);
    }
}
