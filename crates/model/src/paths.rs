//! Where the app keeps its files (ARCHITECTURE.md "What is saved").

use std::path::{Path, PathBuf};

/// Tells the hook where the app keeps its state.
pub const STATE_DIR_VAR: &str = "CODES_HQ_STATE_DIR";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    /// `~/.config/codes-hq`
    pub config_dir: PathBuf,
    /// `~/.local/state/codes-hq`
    pub state_dir: PathBuf,
}

impl Paths {
    /// From `XDG_CONFIG_HOME` / `XDG_STATE_HOME`, falling back to `$HOME`.
    /// `CODES_HQ_HOME` puts both under one folder, for tests and trials.
    ///
    /// `CODES_HQ_STATE_DIR` overrides the state folder. The app sets it for
    /// every agent it starts: herdr-core starts programs from the login
    /// environment, not the app's, so the hook must be told where to write.
    pub fn from_env() -> Self {
        let mut p = Self::from_env_without_override();
        if let Some(dir) = std::env::var_os(STATE_DIR_VAR).map(PathBuf::from).filter(|p| p.is_absolute()) {
            p.state_dir = dir;
        }
        p
    }

    /// The app's own folders. It never takes `CODES_HQ_STATE_DIR`: that is
    /// set in every agent's terminal for the hook, so an app started from
    /// one (`just dev`, `codes-hq try` inside an agent) would otherwise use
    /// the main app's state and ignore `CODES_HQ_HOME`.
    pub fn for_app() -> Self {
        Self::from_env_without_override()
    }

    fn from_env_without_override() -> Self {
        if let Some(root) = std::env::var_os("CODES_HQ_HOME") {
            return Self::under(Path::new(&root));
        }
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"));
        let xdg = |var: &str, fallback: &str| {
            std::env::var_os(var)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(fallback))
        };
        Self {
            config_dir: xdg("XDG_CONFIG_HOME", ".config").join("codes-hq"),
            state_dir: xdg("XDG_STATE_HOME", ".local/state").join("codes-hq"),
        }
    }

    /// Everything under one folder.
    pub fn under(root: &Path) -> Self {
        Self { config_dir: root.join("config"), state_dir: root.join("state") }
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    pub fn office_file(&self) -> PathBuf {
        self.state_dir.join("office.json")
    }

    pub fn agents_dir(&self) -> PathBuf {
        self.state_dir.join("agents")
    }

    pub fn agent_file(&self, id: &str) -> PathBuf {
        self.agents_dir().join(format!("{id}.json"))
    }

    /// Where the office leaves its answer to a permission question (E3).
    pub fn answers_dir(&self) -> PathBuf {
        self.state_dir.join("answers")
    }

    pub fn answer_file(&self, id: &str) -> PathBuf {
        self.answers_dir().join(format!("{id}.json"))
    }

    pub fn hooks_file(&self) -> PathBuf {
        self.state_dir.join("hooks.json")
    }

    /// Our OpenCode plugin, a folder (E6).
    pub fn opencode_plugin_dir(&self) -> PathBuf {
        self.state_dir.join("opencode-plugin")
    }
}

/// Agent ids name files, so only short `[a-z0-9-]` ids are accepted.
pub fn valid_agent_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A new 6-character id, different from every id in `taken`.
pub fn new_agent_id(taken: &[&str]) -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut n = 0u64;
    loop {
        // RandomState is seeded randomly per process: good enough for ids.
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(n);
        let id = format!("{:06x}", h.finish() & 0xff_ffff);
        if !taken.contains(&id.as_str()) {
            return id;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_live_where_the_docs_say() {
        let p = Paths::under(Path::new("/x"));
        assert_eq!(p.agent_file("a7f3c2"), Path::new("/x/state/agents/a7f3c2.json"));
        assert_eq!(p.config_file(), Path::new("/x/config/config.toml"));
        assert_eq!(p.hooks_file(), Path::new("/x/state/hooks.json"));
    }

    #[test]
    fn agent_ids_cannot_escape_the_folder() {
        assert!(valid_agent_id("a7f3c2"));
        assert!(valid_agent_id("m0"));
        for bad in ["", "../x", "a/b", "A7", "a.json", &"a".repeat(33)] {
            assert!(!valid_agent_id(bad), "{bad}");
        }
    }

    #[test]
    fn new_ids_are_valid_and_unique() {
        let a = new_agent_id(&[]);
        assert_eq!(a.len(), 6);
        assert!(valid_agent_id(&a));
        let b = new_agent_id(&[&a]);
        assert_ne!(a, b);
    }
}
