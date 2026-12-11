//! Add project (SPEC §4, D35): the desktop's folder picker, and each
//! folder picked gets an empty desk.

use std::path::{Path, PathBuf};

/// `/home/me/Codes` → `~/Codes`.
pub fn tilde(p: &Path) -> String {
    match std::env::var_os("HOME").map(PathBuf::from) {
        Some(home) if p.starts_with(&home) => match p.strip_prefix(&home) {
            Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => p.display().to_string(),
        },
        _ => p.display().to_string(),
    }
}
