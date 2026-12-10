//! Desktop notifications through `notify-send` (libnotify), so mako or any
//! other notification daemon shows them. Each one waits on its own thread
//! for a click; the UI thread never waits.

use futures::channel::mpsc::UnboundedSender;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

/// Shows a notification. If you click it, `agent` is sent on `clicked`.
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
