//! The office: desks in order, their agents, and settings (`office.json`).

use crate::files::write_atomic;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Up to nine agents per desk (D41): two sit at it, the rest are a "+N"
/// badge. Nine keeps one number key and a one-digit badge each.
pub const MAX_AGENTS_PER_DESK: usize = 9;
/// How many agents sit at a desk in the office (D7).
pub const SEATS_AT_DESK: usize = 2;
/// Terminals have their own limit, so they never take an agent's seat.
pub const MAX_TERMINALS_PER_DESK: usize = 3;
/// The biggest 3D room has 12 cells, one of them the coffee corner (D31).
pub const MAX_DESKS_PER_FLOOR: usize = 11;

/// A floor you named (D31): "Work", "Freelance". Its place in
/// `Office::floors` is its order, top of the list first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Floor {
    pub name: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Avatar {
    #[default]
    Robot,
    Cat,
    Owl,
    /// The grey raccoon (D42), OpenCode's character; for OpenCode accounts.
    Opencode,
    /// The rooster chick (D46), after Lumo from the Hermes companion.
    Chick,
}

impl Avatar {
    /// A slice, not an array, so the private line can be cut without changing a length.
    pub const ALL: &[Avatar] = &[
        Avatar::Robot,
        Avatar::Cat,
        Avatar::Owl,
        Avatar::Opencode,
        Avatar::Chick,
    ];

    /// The name in sprite file names (`robot_claude_idle.png`).
    pub fn sprite_name(self) -> &'static str {
        match self {
            Avatar::Robot => "robot",
            Avatar::Cat => "cat",
            Avatar::Owl => "owl",
            Avatar::Opencode => "opencode",
            Avatar::Chick => "chick",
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

/// How far the office is folded away (D44): the room, a list of desks with
/// their agents, or the narrow rail.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fold {
    #[default]
    Open,
    List,
    Rail,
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
    /// Before D31: how many desks a 3D floor held (5, 8 or 11). Only read
    /// to move an old office onto named floors.
    pub desks_per_floor: u8,
    /// Pixel: `None` is Auto, else 2–5.
    pub columns: Option<u8>,
    /// The terminal's share of the window width, 0.26–0.64.
    pub divider: f32,
    /// Before D44: the office was folded into the rail (D21). Only read, to
    /// move an old office onto `office_fold`.
    #[serde(skip_serializing)]
    pub office_collapsed: bool,
    /// How far the office is folded: open, a list of desks, or the rail (D21, D44).
    pub office_fold: Fold,
    /// The folded list shows each floor's desks under its name (D44).
    pub group_floors: bool,
    /// A sound when an agent needs you or is done, or a command stops (D26).
    pub sounds: bool,
    /// Idle agents leave their desks (E9). Off keeps them seated.
    pub life: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { style: Style::ThreeD, theme: Theme::Auto, avatar: Avatar::Robot, desks_per_floor: 8, columns: None, divider: 0.38, office_collapsed: false, office_fold: Fold::Open, group_floors: true, sounds: true, life: true }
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
    /// A list, so older files with two entries still load.
    #[serde(default)]
    pub avatars: Vec<Option<Avatar>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terminals: Vec<TermSlot>,
    /// Its floor, by place in `Office::floors` (D31).
    #[serde(default)]
    pub floor: usize,
}

impl Desk {
    pub fn new(path: PathBuf) -> Self {
        Self { path, last_account: None, agents: Vec::new(), avatars: Vec::new(), terminals: Vec::new(), floor: 0 }
    }

    /// The folder name, shown as the desk's label.
    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.path.display().to_string())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Office {
    /// Kept in floor order: each floor's desks sit together (`floor_range`).
    pub desks: Vec<Desk>,
    /// Named floors in order (D31). Never empty once loaded.
    pub floors: Vec<Floor>,
    pub settings: Settings,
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

impl Settings {
    /// Moves settings written by an older version onto today's fields.
    pub fn tidy(&mut self) {
        // Before D44 the only fold was the rail.
        if std::mem::take(&mut self.office_collapsed) && self.office_fold == Fold::Open {
            self.office_fold = Fold::Rail;
        }
    }
}

impl Office {
    /// Loads `office.json`; a missing file is an empty office.
    pub fn load(path: &Path) -> Result<Self, LoadError> {
        match std::fs::read(path) {
            Ok(bytes) => {
                let mut o: Office = serde_json::from_slice(&bytes).map_err(|e| LoadError::Corrupt(e.to_string()))?;
                o.tidy_floors();
                o.settings.tidy();
                Ok(o)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut o = Self::default();
                o.tidy_floors();
                Ok(o)
            }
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

    /// Adds a desk on the last floor (or the next with room); a folder that
    /// already has one keeps it. Returns the desk's index.
    pub fn add_desk(&mut self, path: PathBuf) -> usize {
        self.tidy_floors();
        let last = self.floors.len() - 1;
        self.add_desk_to(path, last)
    }

    /// Adds a desk on `floor`. A full floor sends it to the next floor with
    /// room, and if none has room, to a new floor (D31). A folder that
    /// already has a desk keeps it where it is. Returns the desk's index.
    pub fn add_desk_to(&mut self, path: PathBuf, floor: usize) -> usize {
        self.tidy_floors();
        if let Some(i) = self.desk_index(&path) {
            return i;
        }
        let n = self.floors.len();
        let start = floor.min(n - 1);
        let target = (start..n).chain(0..start).find(|&f| self.floor_len(f) < MAX_DESKS_PER_FLOOR).unwrap_or_else(|| self.add_floor(""));
        let at = self.floor_range(target).end;
        let mut desk = Desk::new(path);
        desk.floor = target;
        self.desks.insert(at, desk);
        at
    }

    /// Removes the desk from the office. The folder is never touched.
    pub fn remove_desk(&mut self, index: usize) -> Option<Desk> {
        (index < self.desks.len()).then(|| self.desks.remove(index))
    }

    /// Points a desk at another folder. The desk keeps its place, avatars and
    /// last account. False when that folder already has a desk.
    pub fn set_folder(&mut self, index: usize, path: PathBuf) -> bool {
        if self.desk_index(&path).is_some() {
            return false;
        }
        match self.desks.get_mut(index) {
            Some(d) => {
                d.path = path;
                true
            }
            None => false,
        }
    }

    /// Makes the floors whole: an old office gets its floors as "Floor 1",
    /// "Floor 2", … the way they were filled before (D31), every desk gets a
    /// floor that exists, and the desks are put in floor order.
    pub fn tidy_floors(&mut self) {
        if self.floors.is_empty() {
            let per = (self.settings.desks_per_floor as usize).clamp(1, MAX_DESKS_PER_FLOOR);
            let n = self.desks.len().div_ceil(per).max(1);
            self.floors = (1..=n).map(|i| Floor { name: format!("Floor {i}") }).collect();
            for (i, d) in self.desks.iter_mut().enumerate() {
                d.floor = i / per;
            }
        }
        let last = self.floors.len() - 1;
        for d in &mut self.desks {
            d.floor = d.floor.min(last);
        }
        // Stable: desks keep their order within a floor.
        self.desks.sort_by_key(|d| d.floor);
    }

    /// The desks of a floor, as indices into `desks`.
    pub fn floor_range(&self, floor: usize) -> std::ops::Range<usize> {
        let start = self.desks.iter().take_while(|d| d.floor < floor).count();
        start..start + self.floor_len(floor)
    }

    pub fn floor_len(&self, floor: usize) -> usize {
        self.desks.iter().filter(|d| d.floor == floor).count()
    }

    /// A floor has room for one more desk.
    pub fn has_room(&self, floor: usize) -> bool {
        self.floor_len(floor) < MAX_DESKS_PER_FLOOR
    }

    /// Adds a floor at the end. An empty name becomes "Floor N". Returns it.
    pub fn add_floor(&mut self, name: &str) -> usize {
        let name = name.trim();
        let name = if name.is_empty() { format!("Floor {}", self.floors.len() + 1) } else { name.to_string() };
        self.floors.push(Floor { name });
        self.floors.len() - 1
    }

    /// Renames a floor. An empty name is ignored.
    pub fn rename_floor(&mut self, floor: usize, name: &str) {
        let name = name.trim();
        if let Some(f) = self.floors.get_mut(floor)
            && !name.is_empty()
        {
            f.name = name.to_string();
        }
    }

    /// Swaps a floor with the one above (`up`) or below it in the list.
    pub fn move_floor(&mut self, floor: usize, up: bool) {
        let other = if up { floor.checked_sub(1) } else { Some(floor + 1) };
        let Some(other) = other.filter(|o| *o < self.floors.len()) else { return };
        if floor >= self.floors.len() {
            return;
        }
        self.floors.swap(floor, other);
        for d in &mut self.desks {
            if d.floor == floor {
                d.floor = other;
            } else if d.floor == other {
                d.floor = floor;
            }
        }
        self.desks.sort_by_key(|d| d.floor);
    }

    /// Removes a floor, moving its desks to `to`. Never removes a desk: it
    /// refuses the last floor, and a target without room for them all.
    pub fn remove_floor(&mut self, floor: usize, to: usize) -> bool {
        let n = self.floors.len();
        if n < 2 || floor >= n || (self.floor_len(floor) > 0 && (to >= n || to == floor)) {
            return false;
        }
        if self.floor_len(floor) + self.floor_len(to.min(n - 1)) > MAX_DESKS_PER_FLOOR && self.floor_len(floor) > 0 {
            return false;
        }
        for d in &mut self.desks {
            if d.floor == floor {
                d.floor = to;
            }
        }
        self.floors.remove(floor);
        for d in &mut self.desks {
            if d.floor > floor {
                d.floor -= 1;
            }
        }
        self.desks.sort_by_key(|d| d.floor);
        true
    }

    /// Moves a desk to the end of another floor. Returns its new index, or
    /// `None` when that floor is full or it is already there.
    pub fn move_desk(&mut self, index: usize, to: usize) -> Option<usize> {
        let from = self.desks.get(index)?.floor;
        if from == to || to >= self.floors.len() || !self.has_room(to) {
            return None;
        }
        let mut desk = self.desks.remove(index);
        desk.floor = to;
        let at = self.floor_range(to).end;
        self.desks.insert(at, desk);
        Some(at)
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
    fn chick_avatar_is_listed_and_named() {
        assert!(Avatar::ALL.contains(&Avatar::Chick));
        assert_eq!(Avatar::Chick.sprite_name(), "chick");
        assert_eq!(serde_json::to_string(&Avatar::Chick).unwrap(), "\"chick\"");
    }

    #[test]
    fn opencode_avatar_is_listed_and_named() {
        assert!(Avatar::ALL.contains(&Avatar::Opencode));
        assert_eq!(Avatar::Opencode.sprite_name(), "opencode");
        assert_eq!(serde_json::to_string(&Avatar::Opencode).unwrap(), "\"opencode\"");
    }

    #[test]
    fn old_two_seat_avatars_still_load() {
        let o: Office = serde_json::from_str(r#"{"desks":[{"path":"/a","avatars":["cat",null]}]}"#).unwrap();
        assert_eq!(o.desks[0].avatars, vec![Some(Avatar::Cat), None]);
        let o: Office = serde_json::from_str(r#"{"desks":[{"path":"/a"}]}"#).unwrap();
        assert!(o.desks[0].avatars.is_empty());
    }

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

    fn names(o: &Office) -> Vec<(String, usize)> {
        o.desks.iter().map(|d| (d.name(), d.floor)).collect()
    }

    #[test]
    fn an_old_office_gets_its_floors_as_before() {
        let desks: Vec<String> = (0..10).map(|i| format!(r#"{{"path":"/p/d{i}"}}"#)).collect();
        let json = format!(r#"{{"desks":[{}],"settings":{{"desks_per_floor":8}}}}"#, desks.join(","));
        let dir = temp_dir("old-floors");
        std::fs::write(dir.join("office.json"), json).unwrap();
        let o = Office::load(&dir.join("office.json")).unwrap();
        assert_eq!(o.floors.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Floor 1", "Floor 2"]);
        assert_eq!(o.floor_range(0), 0..8);
        assert_eq!(o.floor_range(1), 8..10);
        // Saved and loaded again, nothing moves.
        o.save(&dir.join("office.json")).unwrap();
        assert_eq!(Office::load(&dir.join("office.json")).unwrap(), o);
        // A new office has one floor.
        assert_eq!(Office::load(&dir.join("none.json")).unwrap().floors.len(), 1);
    }

    #[test]
    fn desks_go_to_their_floor_and_spill_when_full() {
        let mut o = Office::default();
        o.tidy_floors();
        o.rename_floor(0, "Work");
        let free = o.add_floor("Freelance");
        o.add_desk_to("/p/w1".into(), 0);
        assert_eq!(o.add_desk_to("/p/f1".into(), free), 1);
        assert_eq!(o.add_desk_to("/p/w2".into(), 0), 1, "inserted after w1, before the next floor");
        assert_eq!(names(&o), [("w1".into(), 0), ("w2".into(), 0), ("f1".into(), 1)]);
        for i in 0..9 {
            o.add_desk_to(format!("/p/x{i}").into(), 0);
        }
        assert_eq!(o.floor_len(0), MAX_DESKS_PER_FLOOR);
        assert!(!o.has_room(0));
        // Full: the next floor with room.
        let i = o.add_desk_to("/p/late".into(), 0);
        assert_eq!(o.desks[i].floor, 1);
        // Already there: stays.
        assert_eq!(o.add_desk_to("/p/w1".into(), 1), 0);
    }

    #[test]
    fn every_floor_full_makes_a_new_one() {
        let mut o = Office::default();
        for i in 0..MAX_DESKS_PER_FLOOR + 1 {
            o.add_desk(format!("/p/{i}").into());
        }
        assert_eq!(o.floors.len(), 2);
        assert_eq!(o.floors[1].name, "Floor 2");
        assert_eq!(o.floor_len(1), 1);
    }

    #[test]
    fn floors_move_and_take_their_desks() {
        let mut o = Office::default();
        o.add_desk("/p/a".into());
        o.add_floor("B");
        o.add_desk_to("/p/b".into(), 1);
        o.move_floor(1, true);
        assert_eq!(o.floors[0].name, "B");
        assert_eq!(names(&o), [("b".into(), 0), ("a".into(), 1)]);
        o.move_floor(0, true); // already on top
        assert_eq!(o.floors[0].name, "B");
        let at = o.move_desk(1, 0).unwrap();
        assert_eq!(at, 1);
        assert_eq!(o.floor_len(0), 2);
        assert_eq!(o.move_desk(0, 0), None);
    }

    #[test]
    fn removing_a_floor_never_loses_a_desk() {
        let mut o = Office::default();
        o.add_desk("/p/a".into());
        assert!(!o.remove_floor(0, 0), "the last floor stays");
        o.add_floor("Two");
        o.add_desk_to("/p/b".into(), 1);
        o.add_floor("Three");
        assert!(!o.remove_floor(1, 1), "desks need somewhere else to go");
        assert!(o.remove_floor(1, 2));
        assert_eq!(o.floors.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Floor 1", "Three"]);
        assert_eq!(names(&o), [("a".into(), 0), ("b".into(), 1)]);
        // An empty floor goes without asking where.
        o.add_floor("Empty");
        assert!(o.remove_floor(2, 99));
        assert_eq!(o.desks.len(), 2);
    }

    #[test]
    fn a_floor_without_room_cant_take_a_removed_floors_desks() {
        let mut o = Office::default();
        for i in 0..MAX_DESKS_PER_FLOOR {
            o.add_desk(format!("/p/{i}").into());
        }
        o.add_floor("B");
        o.add_desk_to("/p/b".into(), 1);
        assert!(!o.remove_floor(1, 0));
        assert_eq!(o.move_desk(o.desks.len() - 1, 0), None);
    }



    #[test]
    fn old_office_files_with_places_still_load() {
        // Before D35 the office remembered places for Add projects.
        let o: Office = serde_json::from_str(r#"{"desks":[],"places":["/a"],"hidden_places":["/b"]}"#).unwrap();
        assert!(o.desks.is_empty());
    }

    #[test]
    fn old_settings_without_a_theme_follow_omarchy() {
        let o: Office = serde_json::from_str(r#"{"desks":[],"settings":{"style":"pixel"}}"#).unwrap();
        assert_eq!((o.settings.style, o.settings.theme), (Style::Pixel, Theme::Auto));
        let s: Settings = serde_json::from_str(r#"{"theme":"night"}"#).unwrap();
        assert_eq!(s.theme, Theme::Night);
        assert_eq!(s.office_fold, Fold::Open);
        assert!(s.group_floors);
    }

    #[test]
    fn office_life_is_on_in_old_files_and_off_is_remembered() {
        let s: Settings = serde_json::from_str(r#"{"style":"pixel"}"#).unwrap();
        assert!(s.life);
        let off = Settings { life: false, ..Settings::default() };
        let back: Settings = serde_json::from_str(&serde_json::to_string(&off).unwrap()).unwrap();
        assert!(!back.life);
    }

    #[test]
    fn a_folded_office_is_remembered() {
        for fold in [Fold::List, Fold::Rail] {
            let s = Settings { office_fold: fold, group_floors: false, ..Settings::default() };
            let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
            assert_eq!((back.office_fold, back.group_floors), (fold, false));
        }
    }

    #[test]
    fn an_office_folded_before_d44_opens_as_the_rail() {
        let mut s: Settings = serde_json::from_str(r#"{"office_collapsed":true}"#).unwrap();
        s.tidy();
        assert_eq!(s.office_fold, Fold::Rail);
        assert!(!serde_json::to_string(&s).unwrap().contains("office_collapsed"));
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
    fn changing_a_desks_folder_keeps_its_place() {
        let mut o = Office::default();
        o.add_desk("/a".into());
        o.add_desk("/b".into());
        o.desks[0].last_account = Some("cwork".into());
        assert!(!o.set_folder(0, "/b".into()), "taken by the other desk");
        assert!(o.set_folder(0, "/c".into()));
        assert_eq!(o.desks[0].path, Path::new("/c"));
        assert_eq!(o.desks[0].last_account.as_deref(), Some("cwork"));
        assert!(!o.set_folder(9, "/d".into()));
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
