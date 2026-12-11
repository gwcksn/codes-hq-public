//! `~/.config/codes-hq/config.toml`: edited by hand, created on first run.

use crate::files::write_atomic;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub label: String,
    /// Program and arguments. herdr-core starts it directly, so it must be a
    /// real program on PATH, not a shell alias.
    pub command: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// How its agents dress. Left out, accounts take turns in name order:
    /// the first casual, the second in a tie, and so on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outfit: Option<Outfit>,
}

/// The two outfits every avatar is drawn in (RENDERING.md), so two accounts
/// side by side are easy to tell apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outfit {
    /// Teal, a blue visor on the robot.
    Casual,
    /// Collar and tie, a purple visor on the robot.
    Tie,
}

impl Outfit {
    /// The account part of a sprite file name, `<avatar>_<outfit>_<mood>.png`.
    /// The files keep the names of the two accounts they were drawn for.
    pub fn sprite(self) -> &'static str {
        match self {
            Outfit::Casual => "claude",
            Outfit::Tie => "cwork",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalConfig {
    pub font: String,
    pub size: f32,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self { font: "Lilex".into(), size: 12.0 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    #[default]
    Full,
    /// First frame only, no floating symbols (RENDERING.md).
    Reduced,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub accounts: BTreeMap<String, Account>,
    #[serde(default)]
    pub terminal: TerminalConfig,
    /// Parent folders shown in Add projects. `~` is allowed. Left out,
    /// the usual ones are suggested ([`SUGGESTED_PLACES`]).
    #[serde(default)]
    pub places: Option<Vec<String>>,
    #[serde(default)]
    pub motion: Motion,
    /// Idle agents walk around the office (E9). Off keeps them at their desks.
    #[serde(default = "yes")]
    pub life: bool,
}

fn yes() -> bool {
    true
}

/// What a new config file says. Comments help whoever edits it by hand.
pub const DEFAULT_TEXT: &str = r#"# Codes HQ settings. Edit by hand; the app reads this at start.

# Parent folders listed in "Add projects". Left out, the app lists the usual
# ones that exist (~/Code, ~/Projects, ~/src, …). Browse… adds more.
# places = ["~/Code", "~/Projects"]

# "full" or "reduced" (first frame only, no floating symbols).
motion = "full"

# Idle agents leave their desks for coffee, a nap, a chat, the plants or a
# game, and run back when work arrives. false keeps them at their desks.
life = true

# Each account is one way to start Claude Code. With more than one, a new
# agent asks which to use. `outfit` is "casual" or "tie"; left out, accounts
# take turns in name order.
[accounts.claude]
label = "Personal account"
command = ["claude"]

# A second login, kept apart by its own config folder:
# [accounts.work]
# label = "Work account"
# command = ["claude"]
# env = { CLAUDE_CONFIG_DIR = "/home/you/.claude-work" }
# outfit = "tie"

[terminal]
# Lilex 12 is herdr desktop's default.
font = "Lilex"
size = 12
"#;

/// Places offered when `config.toml` names none. Only those that exist are shown.
pub const SUGGESTED_PLACES: &[&str] =
    &["~/Code", "~/code", "~/Codes", "~/codes", "~/Projects", "~/projects", "~/src", "~/dev", "~/Developer", "~/repos"];

impl Default for Config {
    fn default() -> Self {
        toml::from_str(DEFAULT_TEXT).expect("default config parses")
    }
}

impl Config {
    /// Reads the config, writing the default first if there is none.
    pub fn load_or_create(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                write_atomic(path, DEFAULT_TEXT.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
                Ok(Self::default())
            }
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// How agents of `account` dress: its `outfit`, or turns in name order.
    /// An account no longer in the config is casual.
    pub fn outfit(&self, account: &str) -> Outfit {
        match self.accounts.iter().position(|(k, _)| k == account) {
            Some(i) => self.accounts[account].outfit.unwrap_or(if i % 2 == 0 { Outfit::Casual } else { Outfit::Tie }),
            None => Outfit::Casual,
        }
    }

    /// `places` (or the suggested ones) with `~` expanded. They may not exist.
    pub fn place_paths(&self, home: &Path) -> Vec<PathBuf> {
        let suggested = || SUGGESTED_PLACES.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        self.places
            .clone()
            .unwrap_or_else(suggested)
            .iter()
            .map(|p| match p.strip_prefix("~/") {
                Some(rest) => home.join(rest),
                None if p == "~" => home.to_path_buf(),
                None => PathBuf::from(p),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::temp_dir;

    #[test]
    fn default_has_one_plain_account() {
        let c = Config::default();
        assert_eq!(c.accounts.len(), 1);
        assert_eq!(c.accounts["claude"].command, ["claude"]);
        assert_eq!(c.outfit("claude"), Outfit::Casual);
        assert_eq!((c.terminal.font.as_str(), c.terminal.size), ("Lilex", 12.0));
        assert_eq!(c.motion, Motion::Full);
    }

    #[test]
    fn first_run_writes_the_default() {
        let file = temp_dir("config-new").join("config/config.toml");
        let c = Config::load_or_create(&file).unwrap();
        assert_eq!(c, Config::default());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), DEFAULT_TEXT);
    }

    #[test]
    fn hand_edits_are_read() {
        let file = temp_dir("config-edit").join("config.toml");
        std::fs::write(
            &file,
            r#"
[accounts.cwork]
label = "Work"
command = ["claude"]
env = { CLAUDE_CONFIG_DIR = "/home/g/.claude-work" }
"#,
        )
        .unwrap();
        let c = Config::load_or_create(&file).unwrap();
        assert_eq!(c.accounts["cwork"].env["CLAUDE_CONFIG_DIR"], "/home/g/.claude-work");
        assert_eq!(c.terminal, TerminalConfig::default());
        assert!(c.places.is_none());
    }

    #[test]
    fn looks_take_turns_unless_set() {
        let c: Config = toml::from_str(
            r#"
[accounts.claude]
label = "P"
command = ["claude"]
[accounts.cwork]
label = "W"
command = ["cwork"]
[accounts.zed]
label = "Z"
command = ["claude"]
outfit = "tie"
"#,
        )
        .unwrap();
        assert_eq!(c.outfit("claude"), Outfit::Casual);
        assert_eq!(c.outfit("cwork"), Outfit::Tie);
        assert_eq!(c.outfit("zed"), Outfit::Tie);
        assert_eq!(c.outfit("gone"), Outfit::Casual);
        assert_eq!((Outfit::Casual.sprite(), Outfit::Tie.sprite()), ("claude", "cwork"));
    }

    #[test]
    fn a_broken_file_is_an_error() {
        let file = temp_dir("config-bad").join("config.toml");
        std::fs::write(&file, "accounts = 3").unwrap();
        assert!(Config::load_or_create(&file).is_err());
    }

    #[test]
    fn places_expand_home() {
        let c: Config = toml::from_str("accounts = {}\nplaces = [\"~/Codes\", \"~\", \"/srv/x\"]").unwrap();
        assert_eq!(
            c.place_paths(Path::new("/home/g")),
            [PathBuf::from("/home/g/Codes"), PathBuf::from("/home/g"), PathBuf::from("/srv/x")]
        );
    }

    #[test]
    fn no_places_means_the_suggested_ones() {
        let c = Config::default();
        assert!(c.places.is_none());
        let paths = c.place_paths(Path::new("/home/g"));
        assert_eq!(paths.len(), SUGGESTED_PLACES.len());
        assert!(paths.contains(&PathBuf::from("/home/g/Projects")));
        let none: Config = toml::from_str("accounts = {}\nplaces = []").unwrap();
        assert!(none.place_paths(Path::new("/home/g")).is_empty());
    }
}
