//! `~/.config/codes-hq/config.toml`: edited by hand, created on first run.

use crate::files::write_atomic;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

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
    /// Which program `command` starts, and so how it reports (E6, D38).
    #[serde(default, skip_serializing_if = "Program::is_claude")]
    pub program: Program,
    /// Off: not offered for new agents. Running ones keep running.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
}

impl Default for Account {
    fn default() -> Self {
        Self { label: String::new(), command: Vec::new(), env: BTreeMap::new(), outfit: None, program: Program::Claude, enabled: true }
    }
}

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

/// The program an account starts (E6, D38). Only the way it reports its
/// state differs; desks, terminals and the office are the same for all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Program {
    /// Claude Code: hooks through `--settings`.
    #[default]
    Claude,
    /// OpenCode: our plugin through `OPENCODE_CONFIG_CONTENT`, with `--standalone`.
    Opencode,
    /// Anything else: no reports, so the desk shows only running or ended.
    Other,
}

impl Program {
    pub const ALL: [Program; 3] = [Program::Claude, Program::Opencode, Program::Other];

    pub fn is_claude(&self) -> bool {
        *self == Program::Claude
    }

    /// It tells the office what it's doing (idle, working, needs you, done).
    pub fn reports_state(self) -> bool {
        self != Program::Other
    }

    /// It makes its own git copy (`claude --worktree`); for the others the
    /// office makes it (D39).
    pub fn makes_own_worktree(self) -> bool {
        self == Program::Claude
    }

    pub fn label(self) -> &'static str {
        match self {
            Program::Claude => "Claude Code",
            Program::Opencode => "OpenCode",
            Program::Other => "Other program",
        }
    }

    /// The command a new account of this kind starts with.
    pub fn default_command(self) -> &'static str {
        match self {
            Program::Claude => "claude",
            Program::Opencode => "opencode",
            Program::Other => "",
        }
    }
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
    #[serde(default)]
    pub motion: Motion,
}

/// What a new config file says. Comments help whoever edits it by hand.
pub const DEFAULT_TEXT: &str = r#"# Codes HQ settings. Edit by hand; the app reads this at start.

# "full" or "reduced" (first frame only, no floating symbols).
motion = "full"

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

# Another program. `program` is "claude" (left out), "opencode" or "other"
# (no states: the desk shows only running or ended). `enabled = false`
# hides an account from new agents.
# [accounts.opencode]
# label = "OpenCode"
# program = "opencode"
# command = ["opencode"]

[terminal]
# Lilex 12 is herdr desktop's default.
font = "Lilex"
size = 12
"#;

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
    /// Accounts offered for a new agent, in name order.
    pub fn enabled_accounts(&self) -> impl Iterator<Item = (&String, &Account)> {
        self.accounts.iter().filter(|(_, a)| a.enabled)
    }

    /// Changes `config.toml` through `edit` (Settings › Agents, D40): the
    /// file's comments and order stay, and a result that wouldn't load is
    /// never written. Returns the config as it is now.
    pub fn edit_file(path: &Path, edit: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<(), String>) -> Result<Config, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => DEFAULT_TEXT.to_string(),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e| format!("{}: {e}", path.display()))?;
        edit(&mut doc)?;
        let out = doc.to_string();
        let config: Config = toml::from_str(&out).map_err(|e| format!("{}: {e}", path.display()))?;
        write_atomic(path, out.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(config)
    }

    pub fn outfit(&self, account: &str) -> Outfit {
        match self.accounts.iter().position(|(k, _)| k == account) {
            Some(i) => self.accounts[account].outfit.unwrap_or(if i % 2 == 0 { Outfit::Casual } else { Outfit::Tie }),
            None => Outfit::Casual,
        }
    }

}

/// Turns account `key` on or off. Turning one on removes the line, as
/// `enabled` is left out when true.
pub fn set_enabled(doc: &mut toml_edit::DocumentMut, key: &str, on: bool) -> Result<(), String> {
    let account = doc
        .get_mut("accounts")
        .and_then(|a| a.get_mut(key))
        .and_then(|a| a.as_table_like_mut())
        .ok_or_else(|| format!("no account {key:?} in config.toml"))?;
    if on {
        account.remove("enabled");
    } else {
        account.insert("enabled", toml_edit::value(false));
    }
    Ok(())
}

/// Adds `[accounts.<key>]` at the end of the accounts.
pub fn add_account(doc: &mut toml_edit::DocumentMut, key: &str, account: &Account) -> Result<(), String> {
    if account.label.trim().is_empty() || account.command.first().is_none_or(|c| c.trim().is_empty()) {
        return Err("An account needs a name and a command".into());
    }
    let accounts = doc
        .entry("accounts")
        .or_insert_with(toml_edit::table)
        .as_table_mut()
        .ok_or("`accounts` in config.toml isn't a table")?;
    accounts.set_implicit(true);
    if accounts.contains_key(key) {
        return Err(format!("There is already an account {key:?}"));
    }
    let mut t = toml_edit::Table::new();
    t.insert("label", toml_edit::value(account.label.trim()));
    if !account.program.is_claude() {
        let program = toml::Value::try_from(account.program).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
        t.insert("program", toml_edit::value(program));
    }
    let mut command = toml_edit::Array::new();
    for part in &account.command {
        command.push(part.as_str());
    }
    t.insert("command", toml_edit::value(command));
    if !account.env.is_empty() {
        let mut env = toml_edit::InlineTable::new();
        for (k, v) in &account.env {
            env.insert(k, v.as_str().into());
        }
        t.insert("env", toml_edit::value(env));
    }
    accounts.insert(key, toml_edit::Item::Table(t));
    Ok(())
}

/// A key for a new account from its name: `My OpenCode` → `my-opencode`,
/// with `-2`, `-3`… when it's taken.
pub fn account_key<'a>(label: &str, taken: impl IntoIterator<Item = &'a String> + Clone) -> String {
    let mut base: String = label
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while base.contains("--") {
        base = base.replace("--", "-");
    }
    let base = match base.trim_matches('-') {
        "" => "agent".to_string(),
        b => b.to_string(),
    };
    let free = |k: &str| !taken.clone().into_iter().any(|t| t == k);
    if free(&base) {
        return base;
    }
    (2..).map(|n| format!("{base}-{n}")).find(|k| free(k)).expect("a free key")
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
    fn an_old_account_is_claude_and_on() {
        let c: Config = toml::from_str("[accounts.claude]\nlabel = \"P\"\ncommand = [\"claude\"]\n").unwrap();
        assert_eq!(c.accounts["claude"].program, Program::Claude);
        assert!(c.accounts["claude"].enabled);
    }

    #[test]
    fn program_and_enabled_are_read() {
        let c: Config = toml::from_str(
            r#"
[accounts.claude]
label = "P"
command = ["claude"]
enabled = false
[accounts.oc]
label = "OpenCode"
program = "opencode"
command = ["opencode"]
"#,
        )
        .unwrap();
        assert_eq!(c.accounts["oc"].program, Program::Opencode);
        assert!(!c.accounts["claude"].enabled);
        assert_eq!(c.enabled_accounts().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["oc"]);
        assert!(Program::Opencode.reports_state() && !Program::Other.reports_state());
        assert!(Program::Claude.makes_own_worktree() && !Program::Opencode.makes_own_worktree());
    }

    #[test]
    fn settings_edits_keep_comments() {
        let file = temp_dir("config-agents").join("config.toml");
        std::fs::write(&file, DEFAULT_TEXT).unwrap();
        let oc = Account { label: "OpenCode".into(), command: vec!["opencode".into()], program: Program::Opencode, ..Default::default() };
        let c = Config::edit_file(&file, |doc| add_account(doc, "opencode", &oc)).unwrap();
        assert_eq!(c.accounts["opencode"], oc);
        let c = Config::edit_file(&file, |doc| set_enabled(doc, "claude", false)).unwrap();
        assert!(!c.accounts["claude"].enabled);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("# A second login, kept apart by its own config folder:"), "comments stay");
        assert!(text.contains("[accounts.opencode]\nlabel = \"OpenCode\"\nprogram = \"opencode\"\ncommand = [\"opencode\"]"), "{text}");
        let c = Config::edit_file(&file, |doc| set_enabled(doc, "claude", true)).unwrap();
        assert!(c.accounts["claude"].enabled);
        assert!(!std::fs::read_to_string(&file).unwrap().contains("\nenabled ="));
        // Mistakes are refused and nothing is written.
        assert!(Config::edit_file(&file, |doc| add_account(doc, "opencode", &oc)).is_err());
        assert!(Config::edit_file(&file, |doc| set_enabled(doc, "gone", false)).is_err());
        let empty = Account { label: "X".into(), ..Default::default() };
        assert!(Config::edit_file(&file, |doc| add_account(doc, "x", &empty)).is_err());
    }

    #[test]
    fn account_keys_are_simple_and_free() {
        let taken = ["claude".to_string(), "my-opencode".to_string()];
        assert_eq!(account_key("Work", &taken), "work");
        assert_eq!(account_key("My  OpenCode!", &taken), "my-opencode-2");
        assert_eq!(account_key("Claude", &taken), "claude-2");
        assert_eq!(account_key("☕", &taken), "agent");
    }
}
