//! The office: desks in order, their agents, and settings (`office.json`).

use crate::files::write_atomic;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MAX_AGENTS_PER_DESK: usize = 2;
/// Terminals have their own limit, so they never take an agent's seat.
pub const MAX_TERMINALS_PER_DESK: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Avatar {
    #[default]
    Robot,
    Cat,
    Owl,
}

impl Avatar {
    pub const ALL: [Avatar; 3] = [Avatar::Robot, Avatar::Cat, Avatar::Owl];

    /// The name in sprite file names (`robot_claude_idle.png`).
    pub fn sprite_name(self) -> &'static str {
        match self {
            Avatar::Robot => "robot",
            Avatar::Cat => "cat",
            Avatar::Owl => "owl",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    #[default]
    ThreeD,
    Pixel,
}

/// The office's time of day (D20). Auto follows Omarchy's light/dark mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Auto,
    Evening,
    Night,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub style: Style,
    /// Evening, Night, or Auto (D20).
    pub theme: Theme,
    /// The avatar for agents without their own.
    pub avatar: Avatar,
    /// 3D: 5, 8 or 11.
    pub desks_per_floor: u8,
    /// Pixel: `None` is Auto, else 2–5.
    pub columns: Option<u8>,
    /// The terminal's share of the window width, 0.26–0.64.
    pub divider: f32,
    /// The office is folded into a rail of desks and waiting faces (D21).
    pub office_collapsed: bool,
    /// A sound when an agent needs you or is done, or a command stops (D26).
    pub sounds: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { style: Style::ThreeD, theme: Theme::Auto, avatar: Avatar::Robot, desks_per_floor: 8, columns: None, divider: 0.38, office_collapsed: false, sounds: true }
    }
}

/// One agent sitting at a desk. It stays in `office.json` while its
/// session runs, so it can be matched to its terminal after a restart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSlot {
    pub id: String,
    pub account: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<Avatar>,
    /// `--worktree <name>` when it works in its own copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
}

/// A plain terminal at a desk (D19): your shell, or one command such as
/// `flutter run`. Like an agent it lives in herdr-core, so it survives the
/// app closing. It isn't an agent: no character, no hooks, no states.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermSlot {
    pub id: String,
    /// What it runs; `None` is your shell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Runs in this worktree (an agent's own copy) instead of the desk folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
}

impl TermSlot {
    /// Its name on the tab: the command, or "Terminal".
    pub fn title(&self) -> String {
        self.command.clone().unwrap_or_else(|| "Terminal".into())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Desk {
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_account: Option<String>,
    #[serde(default)]
    pub agents: Vec<AgentSlot>,
    /// Avatars kept after a session ends (SPEC §12), by seat.
    #[serde(default)]
    pub avatars: [Option<Avatar>; MAX_AGENTS_PER_DESK],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terminals: Vec<TermSlot>,
}

impl Desk {
    pub fn new(path: PathBuf) -> Self {
        Self { path, last_account: None, agents: Vec::new(), avatars: [None; MAX_AGENTS_PER_DESK], terminals: Vec::new() }
    }

    /// The folder name, shown as the desk's label.
    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.path.display().to_string())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Office {
    pub desks: Vec<Desk>,
    pub settings: Settings,
    /// Places added with Browse… in Add projects, after the ones in
    /// `config.toml` (which is left for you to edit).
    pub places: Vec<PathBuf>,
    /// Places removed with × in Add projects. Kept so a place from
    /// `config.toml` stays gone without rewriting that hand-edited file.
    pub hidden_places: Vec<PathBuf>,
}

#[derive(Debug)]
pub enum LoadError {
    Io(std::io::Error),
    /// The file is there but isn't valid. The caller decides what to do;
    /// never overwrite it silently.
    Corrupt(String),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Io(e) => write!(f, "{e}"),
            LoadError::Corrupt(e) => write!(f, "not a valid office file: {e}"),
        }
    }
}

impl Office {
    /// Loads `office.json`; a missing file is an empty office.
    pub fn load(path: &Path) -> Result<Self, LoadError> {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| LoadError::Corrupt(e.to_string())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(LoadError::Io(e)),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        write_atomic(path, &bytes)
    }

    pub fn desk_index(&self, path: &Path) -> Option<usize> {
        self.desks.iter().position(|d| d.path == path)
    }

    /// Adds a desk at the end; a folder that already has one keeps it.
    /// Returns the desk's index.
    pub fn add_desk(&mut self, path: PathBuf) -> usize {
        if let Some(i) = self.desk_index(&path) {
            return i;
        }
        self.desks.push(Desk::new(path));
        self.desks.len() - 1
    }

    /// Removes the desk from the office. The folder is never touched.
    pub fn remove_desk(&mut self, index: usize) -> Option<Desk> {
        (index < self.desks.len()).then(|| self.desks.remove(index))
    }

    /// Remembers a parent folder for Add projects, showing it again if it
    /// was removed. Returns false if nothing changed.
    pub fn add_place(&mut self, path: PathBuf) -> bool {
        let was_hidden = self.hidden_places.len();
        self.hidden_places.retain(|p| *p != path);
        if self.places.contains(&path) {
            return was_hidden != self.hidden_places.len();
        }
        self.places.push(path);
        true
    }

    /// Removes a place from Add projects. The folder is never touched.
    pub fn remove_place(&mut self, path: &Path) {
        self.places.retain(|p| p != path);
        if !self.hidden_places.iter().any(|p| p == path) {
            self.hidden_places.push(path.to_path_buf());
        }
    }

    /// The desk and seat of an agent.
    pub fn find_agent(&self, id: &str) -> Option<(usize, usize)> {
        self.desks.iter().enumerate().find_map(|(d, desk)| desk.agents.iter().position(|a| a.id == id).map(|s| (d, s)))
    }

    /// The desk and place of a terminal.
    pub fn find_terminal(&self, id: &str) -> Option<(usize, usize)> {
        self.desks.iter().enumerate().find_map(|(d, desk)| desk.terminals.iter().position(|t| t.id == id).map(|s| (d, s)))
    }

    /// Every id in use, agents' and terminals', so a new one is unique.
    pub fn agent_ids(&self) -> Vec<&str> {
        self.desks
            .iter()
            .flat_map(|d| d.agents.iter().map(|a| a.id.as_str()).chain(d.terminals.iter().map(|t| t.id.as_str())))
            .collect()
    }

    /// The desk a folder belongs to: its own, or the one whose folder holds
    /// it (an agent's worktree lives inside the project).
    pub fn desk_for(&self, folder: &Path) -> Option<usize> {
        self.desk_index(folder).or_else(|| {
            self.desks
                .iter()
                .enumerate()
                .filter(|(_, d)| folder.starts_with(&d.path))
                .max_by_key(|(_, d)| d.path.components().count())
                .map(|(i, _)| i)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::temp_dir;

    #[test]
    fn terminals_are_saved_and_found() {
        let mut o = Office::default();
        let d = o.add_desk("/p/orbit".into());
        o.desks[d].agents.push(AgentSlot { id: "a1".into(), account: "claude".into(), avatar: None, worktree: None });
        o.desks[d].terminals.push(TermSlot { id: "t1".into(), command: Some("flutter run".into()), worktree: None });
        let back: Office = serde_json::from_slice(&serde_json::to_vec(&o).unwrap()).unwrap();
        assert_eq!(back, o);
        assert_eq!(o.find_terminal("t1"), Some((0, 0)));
        assert_eq!(o.agent_ids(), ["a1", "t1"]);
        assert_eq!(o.desks[0].terminals[0].title(), "flutter run");
        // A worktree inside the project belongs to its desk.
        assert_eq!(o.desk_for(Path::new("/p/orbit/.claude/worktrees/orbit-1")), Some(0));
        assert_eq!(o.desk_for(Path::new("/p/other")), None);
    }

    #[test]
    fn places_are_remembered_once() {
        let mut o = Office::default();
        assert!(o.add_place("/a".into()));
        assert!(!o.add_place("/a".into()));
        assert_eq!(o.places, vec![PathBuf::from("/a")]);
    }

    #[test]
    fn removed_places_stay_hidden_until_added_again() {
        let mut o = Office::default();
        o.add_place("/a".into());
        o.remove_place(Path::new("/a"));
        o.remove_place(Path::new("/from-config"));
        assert!(o.places.is_empty());
        assert_eq!(o.hidden_places, [PathBuf::from("/a"), PathBuf::from("/from-config")]);
        assert!(o.add_place("/from-config".into()));
        assert_eq!(o.hidden_places, [PathBuf::from("/a")]);
    }

    #[test]
    fn old_office_files_without_places_load() {
        let o: Office = serde_json::from_str(r#"{"desks":[]}"#).unwrap();
        assert!(o.places.is_empty());
    }

    #[test]
    fn old_settings_without_a_theme_follow_omarchy() {
        let o: Office = serde_json::from_str(r#"{"desks":[],"settings":{"style":"pixel"}}"#).unwrap();
        assert_eq!((o.settings.style, o.settings.theme), (Style::Pixel, Theme::Auto));
        let s: Settings = serde_json::from_str(r#"{"theme":"night"}"#).unwrap();
        assert_eq!(s.theme, Theme::Night);
        assert!(!s.office_collapsed);
    }

    #[test]
    fn a_collapsed_office_is_remembered() {
        let s = Settings { office_collapsed: true, ..Settings::default() };
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(back.office_collapsed);
    }

    #[test]
    fn missing_file_is_an_empty_office() {
        let o = Office::load(&temp_dir("office-missing").join("office.json")).unwrap();
        assert!(o.desks.is_empty());
        assert_eq!(o.settings.desks_per_floor, 8);
    }

    #[test]
    fn save_and_load_round_trip() {
        let file = temp_dir("office-rt").join("state/office.json");
        let mut o = Office::default();
        let i = o.add_desk("/home/g/Codes/bakery".into());
        o.desks[i].last_account = Some("cwork".into());
        o.desks[i].agents.push(AgentSlot { id: "a7f3c2".into(), account: "cwork".into(), avatar: Some(Avatar::Owl), worktree: None });
        o.settings.style = Style::Pixel;
        o.save(&file).unwrap();
        assert_eq!(Office::load(&file).unwrap(), o);
    }

    #[test]
    fn a_folder_gets_one_desk() {
        let mut o = Office::default();
        assert_eq!(o.add_desk("/a".into()), 0);
        assert_eq!(o.add_desk("/b".into()), 1);
        assert_eq!(o.add_desk("/a".into()), 0);
        assert_eq!(o.desks.len(), 2);
    }

    #[test]
    fn removing_a_desk_keeps_the_order() {
        let mut o = Office::default();
        for p in ["/a", "/b", "/c"] {
            o.add_desk(p.into());
        }
        assert_eq!(o.remove_desk(1).unwrap().path, Path::new("/b"));
        assert_eq!(o.desks.iter().map(|d| d.name()).collect::<Vec<_>>(), ["a", "c"]);
        assert!(o.remove_desk(9).is_none());
    }

    #[test]
    fn corrupt_file_is_reported_not_replaced() {
        let file = temp_dir("office-bad").join("office.json");
        std::fs::write(&file, b"{not json").unwrap();
        assert!(matches!(Office::load(&file), Err(LoadError::Corrupt(_))));
        assert_eq!(std::fs::read(&file).unwrap(), b"{not json");
    }

    #[test]
    fn old_files_without_new_fields_still_load() {
        let o: Office = serde_json::from_str(r#"{"desks":[{"path":"/a"}]}"#).unwrap();
        assert_eq!(o.desks[0].agents, []);
        assert_eq!(o.settings, Settings::default());
    }

    #[test]
    fn agents_are_found_by_id() {
        let mut o = Office::default();
        o.add_desk("/a".into());
        o.add_desk("/b".into());
        o.desks[1].agents.push(AgentSlot { id: "x1".into(), account: "claude".into(), avatar: None, worktree: None });
        assert_eq!(o.find_agent("x1"), Some((1, 0)));
        assert_eq!(o.agent_ids(), ["x1"]);
    }
}
