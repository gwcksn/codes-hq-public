//! What a Mac app needs that the Linux one doesn't: the app menu (Hide,
//! Quit) and, when opened from Finder or Spotlight, your shell's PATH.

use gpui::{App, KeyBinding, Menu, MenuItem};
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

gpui::actions!(codes_hq, [Quit, Hide, HideOthers]);

/// The app menu, and Cmd+Q / Cmd+H as every Mac app has them.
pub fn set_menus(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
    ]);
    cx.set_menus([Menu {
        name: "Codes HQ".into(),
        items: vec![
            MenuItem::action("Hide Codes HQ", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::separator(),
            MenuItem::action("Quit Codes HQ", Quit),
        ],
        disabled: false,
    }]);
}

/// Opened from Finder or Spotlight, an app gets launchd's bare PATH, which
/// has neither `claude` nor `hc`. Ask your login shell for its PATH instead,
/// as Terminal would set it up. Started from a terminal, PATH is already
/// yours and nothing changes. Call before any other thread starts.
pub fn take_shell_path() {
    if std::env::var_os("TERM").is_some() {
        return;
    }
    let Some(path) = shell_path() else {
        log::warn!("couldn't read your shell's PATH; claude and hc may not be found");
        return;
    };
    // SAFETY: called first thing in main, while this is the only thread.
    unsafe { std::env::set_var("PATH", path) };
}

fn shell_path() -> Option<String> {
    const MARK: &str = "__CODES_HQ_PATH__";
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    // Interactive too: nvm and friends often set PATH in .zshrc only.
    let mut child = Command::new(shell)
        .args(["-l", "-i", "-c", &format!("printf '\\n{MARK}%s\\n' \"$PATH\"")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // A shell that waits for input must not keep the app from opening.
    let deadline = Instant::now() + Duration::from_secs(5);
    while child.try_wait().ok()?.is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    let path = out.lines().find_map(|l| l.strip_prefix(MARK))?.trim();
    (!path.is_empty()).then(|| path.to_string())
}
