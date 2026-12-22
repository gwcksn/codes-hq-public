//! Desktop notifications through `notify-send` (libnotify), so mako or any
//! other notification daemon shows them. Each one waits on its own thread
//! for a click; the UI thread never waits. On macOS they go through
//! `osascript`, which can't report a click.

use futures::channel::mpsc::UnboundedSender;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

/// A start-up error, before there is a window. Waits, as the app exits next.
pub fn error(body: &str) {
    #[cfg(not(target_os = "macos"))]
    let _ = Command::new("notify-send").args(["--app-name=Codes HQ", "--urgency=critical", "--", "Codes HQ didn't start", body]).status();
    #[cfg(target_os = "macos")]
    let _ = Command::new("osascript")
        .args(["-e", "on run argv\n display notification (item 1 of argv) with title \"Codes HQ didn't start\"\nend run", body])
        .status();
}

/// Shows a notification. If you click it, `agent` is sent on `clicked`.
#[cfg(not(target_os = "macos"))]
pub fn send(title: String, body: String, agent: String, clicked: UnboundedSender<String>) {
    std::thread::Builder::new()
        .name("notify".into())
        .spawn(move || {
            let mut cmd = Command::new("notify-send");
            cmd.args(["--app-name=Codes HQ", "--action=default=Open", "--", &title]);
            if !body.is_empty() {
                cmd.arg(&body);
            }
            match cmd.output() {
                // With an action, notify-send waits and prints the one chosen.
                Ok(out) if String::from_utf8_lossy(&out.stdout).trim() == "default" => {
                    let _ = clicked.unbounded_send(agent);
                }
                Ok(_) => {}
                Err(e) => {
                    static WARNED: AtomicBool = AtomicBool::new(false);
                    if !WARNED.swap(true, Ordering::Relaxed) {
                        log::warn!("notify-send didn't run ({e}); install libnotify for notifications");
                    }
                }
            }
        })
        .ok();
}

/// Shows a notification. A plain binary can't hear clicks on macOS (that
/// needs a signed app bundle), so `clicked` is never sent.
#[cfg(target_os = "macos")]
pub fn send(title: String, body: String, _agent: String, _clicked: UnboundedSender<String>) {
    std::thread::Builder::new()
        .name("notify".into())
        .spawn(move || {
            // Title and body go in as arguments, never into the script text.
            let script = "on run argv\n display notification (item 2 of argv) with title (item 1 of argv)\nend run";
            match Command::new("osascript").args(["-e", script, &title, &body]).output() {
                Ok(out) if !out.status.success() => warn_once(&String::from_utf8_lossy(&out.stderr)),
                Ok(_) => {}
                Err(e) => warn_once(&e.to_string()),
            }
        })
        .ok();
}

#[cfg(target_os = "macos")]
fn warn_once(why: &str) {
    static WARNED: AtomicBool = AtomicBool::new(false);
    if !WARNED.swap(true, Ordering::Relaxed) {
        log::warn!("osascript couldn't show a notification ({})", why.trim());
    }
}
