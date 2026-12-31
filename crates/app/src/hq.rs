//! The app's state: desks, agents, their states and the backend. One GPUI
//! entity; the views read it and call its methods.

use crate::assets::{ImageKey, Loaded};
use crate::office::images;
use crate::{agents, omarchy, saver::Saver, theme, watcher::StateWatcher};
use codes_hq_backend::{BackendEvent, FakeBackend, HcBackend, SessionBackend, TerminalId, TerminalInfo};
use codes_hq_model::office::{Avatar, Fold, Style, Theme};
use codes_hq_model::reconcile::Found;
use codes_hq_model::office::{MAX_AGENTS_PER_DESK, MAX_TERMINALS_PER_DESK};
use codes_hq_model::{AgentRecord, AgentSlot, Config, Outfit, Event, Office, Paths, State, TermSlot, next, paths::new_agent_id};
use futures::StreamExt;
use futures::channel::mpsc as async_mpsc;
use gpui::{Context, EventEmitter, Task};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// `--demo` desks: name, account ("" = nobody), state.
pub const DEMO: [(&str, &str, State); 5] = [
    ("bakery", "cwork", State::Working),
    ("kite", "claude", State::NeedsYou),
    ("recipes", "claude", State::Done),
    ("atlas", "cwork", State::Idle),
    ("garden-planner-v2", "", State::NoSession),
];

/// `--demo-big` adds these: 12 desks, so a second floor (M5's check).
pub const DEMO_MORE: [(&str, &str, State); 7] = [
    ("blog", "claude", State::Working),
    ("ledger", "cwork", State::Idle),
    ("podcast", "claude", State::Working),
    ("configs", "", State::NoSession),
    ("weather-app", "cwork", State::NeedsYou),
    ("survey", "claude", State::Done),
    ("wiki", "cwork", State::NeedsYou),
];

/// In the demo these desks get a second agent (design/previews/13-two-agents.png).
const DEMO_SECOND: [(&str, &str, State); 1] = [("bakery", "claude", State::Idle)];

/// `--demo` questions the office can answer (E3, design/enhancements/previews):
/// kite's is short, wiki's (`--demo-big`) has to be shown whole first.
fn demo_ask(name: &str) -> Option<codes_hq_model::Ask> {
    let full = match name {
        "kite" => "npm test",
        "wiki" => "npm run migrate:staging -- --table pages --set-timezone Asia/Jakarta --backup backups/pages-1210.sql && npm test -- --run src/pages",
        _ => return None,
    };
    Some(codes_hq_model::Ask { key: format!("demo-{name}"), verb: "Run".into(), full: full.into() })
}

fn demo_entry(name: &str) -> Option<&'static (&'static str, &'static str, State)> {
    DEMO.iter().chain(DEMO_MORE.iter()).find(|d| d.0 == name)
}

/// A terminal's program, as herdr-core reports it (D19).
#[derive(Clone, Debug)]
pub struct Shell {
    pub terminal: TerminalId,
    /// `None` while it runs; then its exit code (`None` inside when killed).
    pub exit: Option<Option<i32>>,
    /// Claude Code runs in it, started by hand (D36): its state from its own
    /// status reports. It sits at the desk like an agent.
    pub claude: Option<State>,
}

/// What a terminal's tab and the desk lamp show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
    Running,
    /// Ended with exit code 0.
    Finished,
    /// Ended any other way: a crash, an error, killed.
    Stopped(Option<i32>),
}

/// What the right side shows for the selected desk (D28).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeskView {
    /// The agent and terminal panes.
    #[default]
    Panes,
    /// Changes (E1).
    Changes,
    /// Files (E2).
    Files,
}

/// The desk lamp: green while a command runs, red once one stopped.
pub const LAMP_RUNNING: u32 = 0x3DDC84;
pub const LAMP_STOPPED: u32 = 0xFF5A5F;

pub enum Connection {
    Connecting,
    Ready(Arc<dyn SessionBackend>),
    /// herdr-core is missing or won't start (SPEC §13).
    Failed(String),
}

pub struct Hq {
    pub paths: Paths,
    pub config: Config,
    pub office: Office,
    pub conn: Connection,
    pub demo: bool,
    /// Last known state per agent id.
    pub records: HashMap<String, AgentRecord>,
    /// The terminal each running agent lives in.
    pub terminals: HashMap<String, TerminalId>,
    pub selected: Option<usize>,
    /// The 3D floor on screen. Follows the selection; the floor list can
    /// show another one.
    pub floor: usize,
    /// Which agent of the selected desk is open (0 or 1).
    pub active: usize,
    /// The + menu's switch: a next agent works in its own copy (a git worktree) rather than the same folder.
    pub own_copy: bool,
    /// Every terminal's program, by terminal id (D19).
    pub shells: HashMap<String, Shell>,
    /// The open tab of the selected desk is terminal `term`, not an agent.
    pub on_term: bool,
    pub term: usize,
    /// The open agent and terminal `term` side by side (SPEC §8).
    pub split: bool,
    /// Whether a desk folder is a git repository (`None` while checking).
    pub git: HashMap<PathBuf, bool>,
    /// Panes, Changes or Files (D28).
    pub view: DeskView,
    /// The last read changes of a folder (E1), by folder.
    pub snaps: HashMap<PathBuf, crate::git::Snapshot>,
    /// What git is doing in a folder: "Committing…", "Pushing…".
    pub git_busy: HashMap<PathBuf, &'static str>,
    /// Folders whose status is being read.
    git_reading: HashSet<PathBuf>,
    /// The window can be seen: only then is git status polled.
    pub window_shown: bool,
    /// Commit messages being written, by folder (E1).
    pub drafts: HashMap<PathBuf, String>,
    /// Folders whose agent is being started (by folder: desk numbers
    /// shift when a desk is removed).
    pub starting: Vec<PathBuf>,
    /// Terminals whose command is being run again.
    restarting: HashSet<String>,
    /// Desk folders that are gone from disk (SPEC §13), checked off the UI thread.
    pub missing: HashSet<PathBuf>,
    /// A short message for the user (failed start, …).
    pub notice: Option<String>,
    /// Omarchy's light/dark mode, for the Auto theme (D20).
    omarchy: theme::Look,
    saver: Saver,
    _omarchy: Option<omarchy::ModeWatcher>,
    _watcher: Option<StateWatcher>,
    _tasks: Vec<Task<()>>,
}

/// Something other views react to.
pub enum HqEvent {
    /// This agent just started needing you, or finished.
    Alert(String),
    /// Reconnected: panes cut off by it must attach again.
    Resync,
}

impl EventEmitter<HqEvent> for Hq {}

/// One card in the waiting bar (SPEC §9).
pub struct Waiting {
    /// The agent's id, or the terminal's when `terminal` is set.
    pub agent: String,
    pub state: State,
    /// A command that stopped (D19), not an agent.
    pub terminal: bool,
    pub title: String,
    /// Short, for the waiting strip: "bakery · agent 2", "orbit · flutter run".
    pub who: String,
    /// Its row in the folded list (D44): "1 claude", "2 cwork".
    pub label: String,
    pub line: Option<String>,
    pub avatar: &'static str,
    /// The outfit part of the sprite name (`Outfit::sprite`).
    pub outfit: &'static str,
    pub accent: u32,
    /// A yes/no permission question the office can answer (E3, D37).
    pub ask: Option<codes_hq_model::Ask>,
}

impl Hq {
    /// The floor a desk is on (D31).
    pub fn floor_of(&self, desk: usize) -> usize {
        self.office.desks.get(desk).map_or(0, |d| d.floor)
    }

    pub fn is_pixel(&self) -> bool {
        self.office.settings.style == Style::Pixel
    }

    // Settings (SPEC §11). Each one is saved at once and never touches a session.

    pub fn set_style(&mut self, style: Style, cx: &mut Context<Self>) {
        self.office.settings.style = style;
        self.save();
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.office.settings.theme = theme;
        self.save();
        self.apply_look(cx);
    }

    /// Omarchy's mode as last read: what Auto shows.
    pub fn omarchy_look(&self) -> theme::Look {
        self.omarchy
    }

    /// The look on screen: the setting, or Omarchy's for Auto.
    pub fn look(&self) -> theme::Look {
        match self.office.settings.theme {
            Theme::Auto => self.omarchy,
            Theme::Evening => theme::Look::Evening,
            Theme::Night => theme::Look::Night,
        }
    }

    /// Every painter reads the look from `theme::pal()`; repaint them all.
    fn apply_look(&mut self, cx: &mut Context<Self>) {
        theme::set_look(self.look());
        cx.notify();
        cx.refresh_windows();
    }

    /// Reads Omarchy's mode now (one small file, before the first frame)
    /// and follows its changes from a background thread.
    fn watch_omarchy(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = omarchy::current_dir() else {
            theme::set_look(self.look());
            return;
        };
        self.omarchy = omarchy::read(&dir);
        theme::set_look(self.look());
        if !dir.is_dir() {
            return;
        }
        match omarchy::ModeWatcher::start(dir, self.omarchy) {
            Ok((w, rx)) => {
                self._omarchy = Some(w);
                self.forward(rx, cx, |hq, look, cx| {
                    hq.omarchy = look;
                    hq.apply_look(cx);
                });
            }
            Err(e) => log::warn!("can't watch Omarchy's theme: {e}"),
        }
    }

    pub fn set_default_avatar(&mut self, avatar: Avatar, cx: &mut Context<Self>) {
        self.office.settings.avatar = avatar;
        self.save();
        cx.notify();
    }

    pub fn set_sounds(&mut self, on: bool, cx: &mut Context<Self>) {
        self.office.settings.sounds = on;
        self.save();
        cx.notify();
    }

    /// Settings › Agents (E6, D40): turns an account on or off in
    /// `config.toml`, in the background. One always stays on.
    pub fn set_account_enabled(&mut self, key: String, on: bool, cx: &mut Context<Self>) {
        if !on && self.config.enabled_accounts().all(|(k, _)| *k == key) {
            self.notice = Some("Keep at least one account on".into());
            return cx.notify();
        }
        let file = self.paths.config_file();
        self.edit_config(cx, move || codes_hq_model::Config::edit_file(&file, |doc| codes_hq_model::config::set_enabled(doc, &key, on)));
    }

    /// Settings › Agents: adds an account after checking that its program
    /// is on the login PATH, where herdr-core will look for it.
    pub fn add_account(&mut self, label: String, program: codes_hq_model::Program, command: String, cx: &mut Context<Self>) {
        let command: Vec<String> = command.split_whitespace().map(String::from).collect();
        let key = codes_hq_model::config::account_key(&label, self.config.accounts.keys());
        let account = codes_hq_model::Account { label, command, program, ..Default::default() };
        let file = self.paths.config_file();
        self.edit_config(cx, move || {
            let program = account.command.first().ok_or("An account needs a command")?;
            if !agents::on_login_path(program) {
                return Err(format!("Can't find {program} on your PATH"));
            }
            codes_hq_model::Config::edit_file(&file, |doc| codes_hq_model::config::add_account(doc, &key, &account))
        });
    }

    /// Runs a `config.toml` change off the UI thread, then uses the result.
    fn edit_config(&mut self, cx: &mut Context<Self>, edit: impl FnOnce() -> Result<Config, String> + Send + 'static) {
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { edit() }).await;
            let _ = this.update(cx, |hq, cx| {
                match result {
                    Ok(config) => {
                        hq.config = config;
                        hq.notice = None;
                    }
                    Err(e) => hq.notice = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_life(&mut self, on: bool, cx: &mut Context<Self>) {
        self.office.settings.life = on;
        self.save();
        cx.notify();
    }

    pub fn set_columns(&mut self, columns: Option<u8>, cx: &mut Context<Self>) {
        self.office.settings.columns = columns;
        self.save();
        cx.notify();
    }

    /// The avatar an agent is drawn with: its own, its seat's, or the default.
    pub fn avatar_of(&self, desk: usize, seat: usize) -> Avatar {
        let d = &self.office.desks[desk];
        let slot = d.agents.get(seat);
        self.avatar_for(slot.and_then(|a| a.avatar), d.avatars.get(seat).copied().flatten(), slot.map_or("", |a| a.account.as_str()))
    }

    /// The avatar an agent is drawn with (D42): its own, else the seat's
    /// remembered one, else OpenCode's character for an OpenCode account,
    /// else the default.
    pub fn avatar_for(&self, own: Option<Avatar>, remembered: Option<Avatar>, account: &str) -> Avatar {
        own.or(remembered)
            .or_else(|| self.config.accounts.get(account).filter(|a| a.program == codes_hq_model::Program::Opencode).map(|_| Avatar::Opencode))
            .unwrap_or(self.office.settings.avatar)
    }

    /// Change avatar for one agent. The desk keeps it after the session ends (SPEC §12).
    pub fn set_agent_avatar(&mut self, desk: usize, seat: usize, avatar: Avatar, cx: &mut Context<Self>) {
        let Some(d) = self.office.desks.get_mut(desk) else { return };
        if let Some(a) = d.agents.get_mut(seat) {
            a.avatar = Some(avatar);
        }
        if seat < MAX_AGENTS_PER_DESK {
            if d.avatars.len() <= seat {
                d.avatars.resize(seat + 1, None);
            }
            d.avatars[seat] = Some(avatar);
        }
        self.save();
        cx.notify();
    }

    /// Use for everyone: the default, and nobody keeps their own.
    pub fn use_for_everyone(&mut self, avatar: Avatar, cx: &mut Context<Self>) {
        self.office.settings.avatar = avatar;
        for d in &mut self.office.desks {
            d.avatars = Default::default();
            for a in &mut d.agents {
                a.avatar = None;
            }
        }
        self.save();
        cx.notify();
    }

    pub fn floor_count(&self) -> usize {
        self.office.floors.len().max(1)
    }

    /// Shows a floor without changing the selection.
    pub fn show_floor(&mut self, floor: usize, cx: &mut Context<Self>) {
        let f = floor.min(self.floor_count() - 1);
        if f != self.floor {
            self.floor = f;
            cx.notify();
        }
    }

    /// The desks on a floor.
    pub fn floor_desks(&self, floor: usize) -> std::ops::Range<usize> {
        self.office.floor_range(floor)
    }

    // Floors (D31, SPEC §10a). Each change is saved at once and never
    // touches a session. Desks move in `office.desks` when floors change,
    // so the selection is kept by folder.

    /// Runs a change to the office's floors, keeping the selected desk.
    fn floors_change(&mut self, change: impl FnOnce(&mut Office) -> bool, cx: &mut Context<Self>) -> bool {
        let path = self.selected.and_then(|d| self.office.desks.get(d)).map(|d| d.path.clone());
        let done = change(&mut self.office);
        self.selected = path.and_then(|p| self.office.desk_index(&p)).or(self.selected.filter(|s| *s < self.office.desks.len()));
        self.floor = self.floor.min(self.floor_count() - 1);
        if done {
            self.save();
        }
        cx.notify();
        done
    }

    pub fn add_floor(&mut self, name: &str, cx: &mut Context<Self>) -> usize {
        let mut at = 0;
        self.floors_change(|o| {
            at = o.add_floor(name);
            true
        }, cx);
        at
    }

    pub fn rename_floor(&mut self, floor: usize, name: &str, cx: &mut Context<Self>) {
        self.floors_change(|o| {
            o.rename_floor(floor, name);
            true
        }, cx);
    }

    /// Up or down in the list; the floor on screen goes with it.
    pub fn move_floor(&mut self, floor: usize, up: bool, cx: &mut Context<Self>) {
        let other = if up { floor.checked_sub(1) } else { Some(floor + 1) };
        let shown = self.floor;
        if self.floors_change(|o| {
            o.move_floor(floor, up);
            true
        }, cx)
            && let Some(o) = other.filter(|o| *o < self.floor_count())
        {
            self.floor = if shown == floor { o } else if shown == o { floor } else { shown };
        }
    }

    /// Removes a floor, its desks going to `to`. False if it can't.
    pub fn remove_floor(&mut self, floor: usize, to: usize, cx: &mut Context<Self>) -> bool {
        let ok = self.floors_change(|o| o.remove_floor(floor, to), cx);
        if ok {
            self.floor = self.selected.map_or(self.floor.min(self.floor_count() - 1), |d| self.floor_of(d));
        }
        ok
    }

    /// Moves a desk to another floor and shows that floor.
    pub fn move_desk(&mut self, desk: usize, to: usize, cx: &mut Context<Self>) {
        let path = self.office.desks.get(desk).map(|d| d.path.clone());
        if self.floors_change(|o| o.move_desk(desk, to).is_some(), cx) && path.is_some_and(|p| self.selected.and_then(|s| self.office.desks.get(s)).is_some_and(|d| d.path == p)) {
            self.floor = to;
        }
    }

    /// The next agent in `state` after the open one, by desk then seat,
    /// wrapping around (the counters and Ctrl+Shift+N). Claude started by
    /// hand in a terminal counts, after the desk's agents (D36). Its id:
    /// an agent's or a terminal's.
    pub fn next_in(&self, state: State) -> Option<String> {
        let all: Vec<(usize, usize, String)> = self
            .office
            .desks
            .iter()
            .enumerate()
            .flat_map(|(d, desk)| {
                let agents = desk.agents.iter().enumerate().filter(|(_, a)| self.agent_state(&a.id) == state).map(move |(m, a)| (d, m, a.id.clone()));
                let claude = desk
                    .terminals
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| self.claude_in(&t.id) == Some(state))
                    .map(move |(t, slot)| (d, MAX_AGENTS_PER_DESK + t, slot.id.clone()));
                agents.chain(claude)
            })
            .collect();
        let open = self.shown();
        let next = match all.iter().position(|(_, _, id)| open.contains(id)) {
            Some(i) => all.get(i + 1),
            None => {
                let here = self.selected.map(|d| (d, if self.on_term { MAX_AGENTS_PER_DESK + self.term } else { self.active }));
                all.iter().find(|(d, m, _)| Some((*d, *m)) > here)
            }
        };
        next.or(all.first()).map(|(_, _, id)| id.clone())
    }

    /// Everyone working at a desk, in seat order: its agents, then Claude
    /// started by hand in its terminals (D36). The folded list (D44) shows
    /// them all; `waiting` keeps those that need you or are done.
    pub fn desk_agents(&self, i: usize) -> Vec<Waiting> {
        let Some(d) = self.office.desks.get(i) else { return vec![] };
        let two = d.agents.len() > 1;
        let mut out = Vec::new();
        for (m, a) in d.agents.iter().enumerate() {
            let state = self.agent_state(&a.id);
            let rec = self.records.get(&a.id).cloned().unwrap_or_default();
            out.push(Waiting {
                agent: a.id.clone(),
                state,
                terminal: false,
                title: codes_hq_model::waiting_title(&d.name(), two.then_some(m + 1), state),
                who: if two { format!("{} · agent {}", d.name(), m + 1) } else { d.name() },
                label: format!("{} {}", m + 1, a.account),
                line: codes_hq_model::waiting_line(&rec),
                avatar: self.avatar_for(a.avatar, d.avatars.get(m).copied().flatten(), &a.account).sprite_name(),
                outfit: self.config.outfit(&a.account).sprite(),
                accent: if m == 0 { self.accent(i) } else { theme::partner_accent(self.accent(i)) },
                ask: if state == State::NeedsYou { rec.ask.clone() } else { None },
            });
        }
        for t in &d.terminals {
            let Some(state) = self.claude_in(&t.id) else { continue };
            out.push(Waiting {
                agent: t.id.clone(),
                state,
                terminal: false,
                title: codes_hq_model::waiting_title(&d.name(), None, state),
                who: format!("{} · claude", d.name()),
                label: "claude in a terminal".into(),
                line: None,
                avatar: self.office.settings.avatar.sprite_name(),
                outfit: Outfit::Casual.sprite(),
                accent: self.accent(i),
                ask: None,
            });
        }
        out
    }

    /// Agents that need you, then those that are done, in desk order.
    pub fn waiting(&self, max: usize) -> Vec<Waiting> {
        let mut out = Vec::new();
        for want in [State::NeedsYou, State::Done] {
            if want == State::Done {
                // Stopped commands come between "needs you" and "done".
                for d in &self.office.desks {
                    for t in d.terminals.iter().filter(|t| t.command.is_some()) {
                        let Some(Run::Stopped(code)) = self.run_of(&t.id) else { continue };
                        out.push(Waiting {
                            agent: t.id.clone(),
                            state: State::NeedsYou,
                            terminal: true,
                            title: format!("{}: {} stopped", d.name(), t.title()),
                            who: format!("{} · {}", d.name(), t.title()),
                            label: t.title(),
                            line: Some(code.map_or("It was ended.".into(), |c| format!("Exit code {c}."))),
                            avatar: "",
                            outfit: "",
                            accent: LAMP_STOPPED,
                            ask: None,
                        });
                    }
                }
            }
            for i in 0..self.office.desks.len() {
                out.extend(self.desk_agents(i).into_iter().filter(|a| a.state == want));
            }
        }
        out.truncate(max);
        out
    }

    pub fn new(paths: Paths, config: Config, office: Office, select: Option<PathBuf>, demo: bool, cx: &mut Context<Self>) -> Self {
        let mut office = office;
        let selected = match select {
            Some(path) => Some(office.add_desk(path)),
            None => (!office.desks.is_empty()).then_some(0),
        };
        let (failed, mut failures) = async_mpsc::unbounded();
        let saver = Saver::start(paths.office_file(), move |e| {
            let _ = failed.unbounded_send(e);
        });
        let last = saver.clone();
        // On the app, not this entity: the window may have dropped it by then.
        (**cx)
            .on_app_quit(move |_| {
                last.flush();
                async {}
            })
            .detach();
        let told = cx.spawn(async move |this, cx| {
            while let Some(e) = failures.next().await {
                let alive = this.update(cx, |hq, cx| {
                    hq.notice = Some(format!("Could not save the office: {e}"));
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        let mut hq = Self {
            paths,
            config,
            office,
            conn: Connection::Connecting,
            demo,
            records: HashMap::new(),
            terminals: HashMap::new(),
            selected,
            floor: 0,
            active: 0,
            own_copy: true,
            shells: HashMap::new(),
            on_term: false,
            term: 0,
            split: false,
            git: HashMap::new(),
            view: DeskView::Panes,
            snaps: HashMap::new(),
            git_busy: HashMap::new(),
            git_reading: HashSet::new(),
            window_shown: true,
            drafts: HashMap::new(),
            starting: Vec::new(),
            restarting: HashSet::new(),
            missing: HashSet::new(),
            notice: None,
            omarchy: theme::Look::Night,
            saver,
            _omarchy: None,
            _watcher: None,
            _tasks: vec![told],
        };
        hq.floor = hq.selected.map_or(0, |d| hq.floor_of(d));
        hq.watch_omarchy(cx);
        hq.save();
        if !demo {
            if let Err(e) = agents::write_hooks_file(&hq.paths) {
                hq.notice = Some(e);
            }
            hq.watch_states(cx);
        }
        hq.connect(cx);
        // The demo's folders are made up, so they'd all look missing.
        if !demo {
            hq.watch_folders(cx);
        }
        hq.watch_git(cx);
        hq
    }

    /// Reads the open desk's changes every 3 s while its tabs are on screen
    /// and the window can be seen (ARCHITECTURE "Changes and Files").
    fn watch_git(&mut self, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
                let alive = this.update(cx, |hq, cx| {
                    let tabs = hq.selected.and_then(|d| hq.office.desks.get(d)).is_some_and(|d| !d.agents.is_empty() || !d.terminals.is_empty());
                    if hq.window_shown && tabs {
                        hq.refresh_git(cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        self._tasks.push(task);
    }

    /// The folder Changes and Files show: the open agent's own copy, or the
    /// desk folder. `true` when it is the desk folder, whose agents' copies
    /// are left out of the lists.
    pub fn work_folder(&self) -> Option<(PathBuf, bool)> {
        let desk = self.selected?;
        let d = self.office.desks.get(desk)?;
        Some(match self.desk_agent(desk).and_then(|a| a.worktree.as_deref()) {
            Some(w) => (agents::worktree_dir(&d.path, w), false),
            None => (d.path.clone(), true),
        })
    }

    /// The account that works at the open desk, for Generate message: the
    /// open agent's, or the first one in the config. A program we can't ask
    /// for a message (`other`, E6) hands it to the first one that can.
    pub fn work_account(&self) -> Option<codes_hq_model::Account> {
        let can = |a: &codes_hq_model::Account| a.program.reports_state();
        let name = self.selected.and_then(|d| self.desk_agent(d)).map(|a| a.account.clone());
        name.and_then(|n| self.config.accounts.get(&n).cloned())
            .filter(can)
            .or_else(|| self.config.enabled_accounts().map(|(_, a)| a).find(|a| can(a)).cloned())
            .or_else(|| self.config.accounts.values().find(|a| can(a)).cloned())
    }

    /// Finds out in the background whether a folder is a git repository.
    /// Only a yes is kept for good: `git init` can come later.
    pub fn check_git(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        if self.git.get(&folder) == Some(&true) {
            return;
        }
        let f = folder.clone();
        cx.spawn(async move |this, cx| {
            let is_git = cx.background_executor().spawn(async move { agents::is_git_repo(&f) }).await;
            let _ = this.update(cx, |hq, cx| {
                let before = hq.git.insert(folder, is_git);
                if before == Some(false) && is_git {
                    hq.refresh_git(cx);
                }
                if before != Some(is_git) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Opens Panes, Changes or Files for the selected desk (D28). Leaving
    /// the panes counts as having looked at them (SPEC §6).
    pub fn show_view(&mut self, view: DeskView, cx: &mut Context<Self>) {
        let before = self.shown();
        self.view = view;
        self.left(before);
        if view != DeskView::Panes {
            self.refresh_git(cx);
        }
        cx.notify();
    }

    /// Reads the open folder's changes again, in the background.
    pub fn refresh_git(&mut self, cx: &mut Context<Self>) {
        let Some((folder, hide)) = self.work_folder() else { return };
        self.check_git(folder.clone(), cx);
        if self.git.get(&folder) == Some(&false) || !self.git_reading.insert(folder.clone()) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let f = folder.clone();
            let snap = cx.background_executor().spawn(async move { crate::git::snapshot(&f, hide) }).await;
            let _ = this.update(cx, |hq, cx| {
                hq.git_reading.remove(&folder);
                if let Ok(snap) = snap {
                    hq.snaps.insert(folder, snap);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Generate message (E1): the desk's account writes one from the staged
    /// diff, in the background. It fills the draft and never commits.
    pub fn generate_message(&mut self, cx: &mut Context<Self>) {
        let Some((folder, _)) = self.work_folder() else { return };
        let Some(account) = self.work_account() else {
            self.notice = Some("No account in config.toml to write the message".into());
            return cx.notify();
        };
        if self.git_busy.contains_key(&folder) {
            return;
        }
        self.git_busy.insert(folder.clone(), "Writing…");
        self.notice = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let f = folder.clone();
            let result = cx.background_executor().spawn(async move { crate::git::generate_message(&f, &account) }).await;
            let _ = this.update(cx, |hq, cx| {
                hq.git_busy.remove(&folder);
                match result {
                    Ok(msg) => {
                        hq.drafts.insert(folder, msg);
                    }
                    Err(e) => hq.notice = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Runs a git action on the open folder in the background, then reads
    /// the changes again. A failure goes to the notice bar.
    pub fn git_do(
        &mut self,
        busy: &'static str,
        action: impl FnOnce(&Path) -> Result<(), String> + Send + 'static,
        done: impl FnOnce(&mut Hq, bool, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some((folder, _)) = self.work_folder() else { return };
        if self.git_busy.contains_key(&folder) {
            return;
        }
        self.git_busy.insert(folder.clone(), busy);
        self.notice = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let f = folder.clone();
            let result = cx.background_executor().spawn(async move { action(&f) }).await;
            let _ = this.update(cx, |hq, cx| {
                hq.git_busy.remove(&folder);
                let ok = result.is_ok();
                if let Err(e) = result {
                    hq.notice = Some(e);
                }
                done(hq, ok, cx);
                hq.refresh_git(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Checks every few seconds which desk folders still exist.
    fn watch_folders(&mut self, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            loop {
                let Ok(paths) = this.update(cx, |hq, _| hq.office.desks.iter().map(|d| d.path.clone()).collect::<Vec<_>>())
                else {
                    break;
                };
                let gone: HashSet<PathBuf> = cx
                    .background_executor()
                    .spawn(async move { paths.into_iter().filter(|p| !p.is_dir()).collect() })
                    .await;
                let alive = this.update(cx, |hq, cx| {
                    if hq.missing != gone {
                        hq.missing = gone;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
                cx.background_executor().timer(std::time::Duration::from_secs(5)).await;
            }
        });
        self._tasks.push(task);
    }

    pub fn is_missing(&self, desk: usize) -> bool {
        self.office.desks.get(desk).is_some_and(|d| self.missing.contains(&d.path))
    }

    pub fn is_starting(&self, desk: usize) -> bool {
        self.office.desks.get(desk).is_some_and(|d| self.starting.contains(&d.path))
    }

    /// Where Add project puts new desks (D35): the open floor, or the
    /// first with room when it is full.
    pub fn floor_for_new_desks(&self) -> usize {
        let n = self.floor_count();
        (self.floor..n).chain(0..self.floor).find(|f| self.office.has_room(*f)).unwrap_or(self.floor)
    }

    /// Gives each folder a desk on `floor` (the next with room when it is
    /// full, D31) and selects the first new one, or the first picked
    /// folder's desk when they all had one already (SPEC §4).
    pub fn add_desks(&mut self, folders: Vec<PathBuf>, floor: usize, cx: &mut Context<Self>) {
        let mut first: Option<PathBuf> = None;
        let existing = folders.first().cloned();
        let selected = self.selected.and_then(|d| self.office.desks.get(d)).map(|d| d.path.clone());
        for f in folders {
            let new = self.office.desk_index(&f).is_none();
            self.office.add_desk_to(f.clone(), floor);
            if new && first.is_none() {
                first = Some(f);
            }
        }
        let first = first.or(existing);
        // Inserting on an earlier floor moves the desks after it.
        self.selected = selected.and_then(|p| self.office.desk_index(&p)).or(self.selected);
        self.save();
        if let Some(i) = first.and_then(|p| self.office.desk_index(&p)) {
            self.selected = None;
            self.select(i, cx);
        }
        cx.notify();
    }

    /// Takes a desk out of the office. Never touches the folder, and only
    /// for a desk with nobody at it.
    pub fn remove_desk(&mut self, desk: usize, cx: &mut Context<Self>) {
        let Some(d) = self.office.desks.get(desk) else { return };
        if !d.terminals.is_empty() {
            self.notice = Some("Close this desk's terminals first: they may still be running something.".into());
            cx.notify();
            return;
        }
        if !d.agents.is_empty() || self.starting.contains(&d.path) {
            return;
        }
        self.office.remove_desk(desk);
        let selected = match self.selected {
            _ if self.office.desks.is_empty() => None,
            Some(s) if s > desk => Some(s - 1),
            Some(s) if s == desk => Some(desk.min(self.office.desks.len() - 1)),
            other => other,
        };
        self.selected = selected;
        self.floor = self.floor.min(self.floor_count() - 1);
        self.save();
        cx.notify();
    }

    /// A desk's folder can only change, like the desk can only go, with
    /// nobody at it: what is running would stay in the old folder.
    pub fn can_change_folder(&mut self, desk: usize, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.office.desks.get(desk) else { return false };
        if !d.terminals.is_empty() {
            self.notice = Some("Close this desk's terminals first: they may still be running something.".into());
            cx.notify();
            return false;
        }
        d.agents.is_empty() && !self.starting.contains(&d.path)
    }

    /// Points the desk at `old` to the folder `new`. Neither folder is touched.
    pub fn change_folder(&mut self, old: &Path, new: PathBuf, cx: &mut Context<Self>) {
        // Found by path: desks may have moved while the picker was open.
        let Some(desk) = self.office.desk_index(old) else { return };
        if old == new || !self.can_change_folder(desk, cx) {
            return;
        }
        if !self.office.set_folder(desk, new.clone()) {
            self.notice = Some(format!("{} already has a desk.", crate::add::tilde(&new)));
            cx.notify();
            return;
        }
        self.missing.remove(old);
        self.save();
        // Selecting again reads the new folder.
        if self.selected == Some(desk) {
            self.selected = None;
            self.select(desk, cx);
        }
        cx.notify();
    }

    /// Saves the office in the background; a failure goes to the notice bar.
    pub fn save(&self) {
        self.saver.save(&self.office);
    }

    pub fn backend(&self) -> Option<Arc<dyn SessionBackend>> {
        match &self.conn {
            Connection::Ready(b) => Some(b.clone()),
            _ => None,
        }
    }

    /// Connects off the UI thread, then re-attaches what's still running.
    pub fn connect(&mut self, cx: &mut Context<Self>) {
        self.conn = Connection::Connecting;
        let demo = self.demo;
        let task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let backend: Arc<dyn SessionBackend> = if demo {
                        Arc::new(FakeBackend::new())
                    } else {
                        Arc::new(HcBackend::connect(&agents::session(), agents::app_labels()).map_err(|e| e.to_string())?)
                    };
                    let list = backend.list().map_err(|e| e.to_string())?;
                    Ok::<_, String>((backend, list))
                })
                .await;
            let _ = this.update(cx, |hq, cx| match result {
                Ok((backend, list)) => {
                    hq.listen(backend.events(), cx);
                    hq.conn = Connection::Ready(backend);
                    hq.reconcile(&list);
                    hq.tidy_shells(cx);
                    if !hq.demo {
                        hq.sweep_old_agents(cx);
                    }
                    if hq.demo {
                        hq.seat_demo(cx);
                    }
                    cx.notify();
                }
                Err(e) => {
                    hq.conn = Connection::Failed(e);
                    cx.notify();
                }
            });
        });
        task.detach();
    }

    /// Deletes what agents that are gone left behind, in the background.
    fn sweep_old_agents(&self, cx: &mut Context<Self>) {
        let paths = self.paths.clone();
        let keep: Vec<String> = self.office.agent_ids().into_iter().map(String::from).collect();
        cx.background_executor()
            .spawn(async move { codes_hq_model::files::sweep(&paths, &keep, std::time::Duration::from_secs(60)) })
            .detach();
    }

    /// `--demo`: the desks and states of `design/previews/03-small-office.png`.
    fn seat_demo(&mut self, cx: &mut Context<Self>) {
        for i in 0..self.office.desks.len() {
            let d = &self.office.desks[i];
            if let Some((_, account, _)) = demo_entry(&d.name())
                && d.agents.is_empty()
                && !account.is_empty()
            {
                self.start(i, account.to_string(), cx);
            }
        }
    }

    /// Forwards a std channel into the UI thread without blocking it.
    fn forward<T: Send + 'static>(
        &mut self,
        rx: std::sync::mpsc::Receiver<T>,
        cx: &mut Context<Self>,
        mut on: impl FnMut(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        let (tx, mut arx) = async_mpsc::unbounded();
        std::thread::spawn(move || {
            for item in rx {
                if tx.unbounded_send(item).is_err() {
                    break;
                }
            }
        });
        let task = cx.spawn(async move |this, cx| {
            while let Some(item) = arx.next().await {
                if this.update(cx, |hq, cx| on(hq, item, cx)).is_err() {
                    break;
                }
            }
        });
        self._tasks.push(task);
    }

    fn watch_states(&mut self, cx: &mut Context<Self>) {
        match StateWatcher::start(self.paths.clone()) {
            Ok((w, rx)) => {
                self._watcher = Some(w);
                self.forward(rx, cx, |hq, (id, rec), cx| {
                    // Moving into "needs you" or "done" is worth telling you about.
                    let before = hq.records.get(&id).map(|r| r.state);
                    let rec = codes_hq_model::reread(hq.records.get(&id), rec);
                    let alert = before.is_some_and(|b| b != rec.state)
                        && matches!(rec.state, State::NeedsYou | State::Done)
                        && hq.terminals.contains_key(&id);
                    hq.records.insert(id.clone(), rec);
                    if alert {
                        cx.emit(HqEvent::Alert(id));
                    }
                    cx.notify();
                });
            }
            Err(e) => self.notice = Some(format!("can't watch agent states: {e}")),
        }
    }

    fn listen(&mut self, rx: std::sync::mpsc::Receiver<BackendEvent>, cx: &mut Context<Self>) {
        self.forward(rx, cx, |hq, ev, cx| {
            match ev {
                BackendEvent::Finished { id, exit_code, .. } if hq.shell_of(&id).is_some() => hq.shell_ended(&id, exit_code, cx),
                BackendEvent::Lost { id } if hq.shell_of(&id).is_some() => hq.shell_ended(&id, None, cx),
                BackendEvent::Finished { id, .. } | BackendEvent::Lost { id } => hq.program_ended(&id),
                BackendEvent::Claude { id, status } => hq.claude_status(&id, status.as_deref(), cx),
                BackendEvent::Resync { terminals } => {
                    hq.reconcile(&terminals);
                    hq.tidy_shells(cx);
                    cx.emit(HqEvent::Resync);
                }
                BackendEvent::Disconnected => {}
            }
            cx.notify();
        });
    }

    /// Matches running terminals to desks (ARCHITECTURE "What is saved").
    fn reconcile(&mut self, list: &[TerminalInfo]) {
        let found: Vec<Found> = list.iter().map(|t| Found { labels: &t.labels, cwd: &t.cwd, live: t.live }).collect();
        self.office.reconcile(&found);
        self.terminals.clear();
        self.shells.clear();
        for t in list {
            if let Some(id) = t.labels.get("agent").filter(|_| t.live && t.labels.contains_key("account")) {
                self.terminals.insert(id.clone(), t.id.clone());
                self.records.entry(id.clone()).or_insert_with(|| AgentRecord { state: State::Idle, ..Default::default() });
            }
            if let Some(id) = t.labels.get("terminal") {
                let claude = t.live.then(|| t.claude.as_deref().map(State::from_claude_status)).flatten();
                self.shells.insert(id.clone(), Shell { terminal: t.id.clone(), exit: (!t.live).then_some(t.exit_code), claude });
            }
        }
        if self.selected.is_none() && !self.office.desks.is_empty() {
            self.selected = Some(0);
        }
        self.save();
    }

    /// The program ended by itself or was ended: the desk goes back to
    /// "no session" (SPEC §13).
    fn program_ended(&mut self, terminal: &TerminalId) {
        let Some(id) = self.terminals.iter().find(|(_, t)| *t == terminal).map(|(a, _)| a.clone()) else { return };
        self.forget_agent(&id);
    }

    fn forget_agent(&mut self, id: &str) {
        self.terminals.remove(id);
        if let Some(rec) = self.records.get_mut(id) {
            *rec = next(rec, &Event::Finished);
        }
        if let Some((d, s)) = self.office.find_agent(id) {
            // If agent 1 leaves, agent 2 becomes agent 1 (SPEC §7).
            self.office.desks[d].agents.remove(s);
            if self.selected == Some(d) {
                let left = self.office.desks[d].agents.len();
                self.active = self.active.min(left.saturating_sub(1));
            }
        }
        self.save();
    }

    /// The agent open at a desk: the active one at the selected desk.
    pub fn desk_agent(&self, desk: usize) -> Option<&AgentSlot> {
        let agents = &self.office.desks.get(desk)?.agents;
        let m = if self.selected == Some(desk) { self.active } else { 0 };
        agents.get(m).or(agents.first())
    }

    /// Changes or Files is open instead of the panes. Only a desk with tabs
    /// has them (D28).
    pub fn on_work(&self) -> bool {
        self.view != DeskView::Panes && self.selected.and_then(|d| self.office.desks.get(d)).is_some_and(|d| !d.agents.is_empty() || !d.terminals.is_empty())
    }

    /// The open terminal tab of the selected desk.
    pub fn desk_term(&self) -> Option<&TermSlot> {
        let ts = &self.office.desks.get(self.selected?)?.terminals;
        ts.get(self.term).or(ts.last())
    }

    /// The panes on screen, by agent or terminal id: the open tab, or the
    /// agent and a terminal with Split.
    pub fn shown(&self) -> Vec<String> {
        let Some(desk) = self.selected else { return vec![] };
        let Some(d) = self.office.desks.get(desk) else { return vec![] };
        if self.on_work() {
            return vec![];
        }
        let agent = self.desk_agent(desk).map(|a| a.id.clone());
        let term = self.desk_term().map(|t| t.id.clone());
        if self.split && agent.is_some() && term.is_some() {
            return agent.into_iter().chain(term).collect();
        }
        // A desk with no agent shows its terminal (D24).
        if (self.on_term || d.agents.is_empty()) && term.is_some() {
            return term.into_iter().collect();
        }
        agent.into_iter().collect()
    }

    /// The pane that gets the keys and the blue edge.
    pub fn current(&self) -> Option<String> {
        if self.on_work() {
            return None;
        }
        let no_agent = self.office.desks.get(self.selected?).is_some_and(|d| d.agents.is_empty());
        match self.desk_term() {
            Some(t) if self.on_term || no_agent => Some(t.id.clone()),
            _ => self.desk_agent(self.selected?).map(|a| a.id.clone()),
        }
    }

    /// The herdr-core terminal behind an agent or a terminal.
    pub fn terminal_of(&self, id: &str) -> Option<TerminalId> {
        self.terminals.get(id).or(self.shells.get(id).map(|s| &s.terminal)).cloned()
    }

    fn shell_of(&self, terminal: &TerminalId) -> Option<String> {
        self.shells.iter().find(|(_, s)| s.terminal == *terminal).map(|(id, _)| id.clone())
    }

    pub fn run_of(&self, id: &str) -> Option<Run> {
        Some(match self.shells.get(id)?.exit {
            None => Run::Running,
            Some(Some(0)) => Run::Finished,
            Some(code) => Run::Stopped(code),
        })
    }

    /// The desk lamp (D19): red if a command stopped, else green while one
    /// runs. Shells don't light it: a shell runs whether your app does or not.
    pub fn lamp(&self, desk: usize) -> Option<u32> {
        let runs: Vec<Run> = self.office.desks.get(desk)?.terminals.iter().filter(|t| t.command.is_some()).filter_map(|t| self.run_of(&t.id)).collect();
        if runs.iter().any(|r| matches!(r, Run::Stopped(_))) {
            Some(LAMP_STOPPED)
        } else if runs.contains(&Run::Running) {
            Some(LAMP_RUNNING)
        } else {
            None
        }
    }

    /// A terminal's program ended. A shell you left with `exit` closes its
    /// tab; a command that stopped lights the lamp red and tells you.
    fn shell_ended(&mut self, terminal: &TerminalId, exit: Option<i32>, cx: &mut Context<Self>) {
        let Some(id) = self.shell_of(terminal) else { return };
        if let Some(s) = self.shells.get_mut(&id) {
            s.exit = Some(exit);
            s.claude = None;
        }
        let command = self.office.find_terminal(&id).and_then(|(d, t)| self.office.desks[d].terminals[t].command.clone());
        match (command, exit) {
            (None, Some(0)) => self.close_terminal(id, cx),
            (Some(_), code) if code != Some(0) => cx.emit(HqEvent::Alert(id)),
            _ => {}
        }
    }

    /// Closes the tabs of shells that were left with `exit` while we were away.
    fn tidy_shells(&mut self, cx: &mut Context<Self>) {
        let done: Vec<String> = self
            .office
            .desks
            .iter()
            .flat_map(|d| d.terminals.iter())
            .filter(|t| t.command.is_none() && self.run_of(&t.id) == Some(Run::Finished))
            .map(|t| t.id.clone())
            .collect();
        for id in done {
            self.close_terminal(id, cx);
        }
    }

    /// Opens agent `m` of a desk.
    pub fn select_agent(&mut self, desk: usize, m: usize, cx: &mut Context<Self>) {
        self.select(desk, cx);
        let n = self.office.desks.get(desk).map_or(0, |d| d.agents.len());
        if m < n && (self.active != m || self.on_term || self.view != DeskView::Panes) {
            let before = self.shown();
            self.view = DeskView::Panes;
            self.active = m;
            self.on_term = false;
            self.left(before);
            cx.notify();
        }
    }

    /// Opens terminal `t` of a desk.
    pub fn select_term(&mut self, desk: usize, t: usize, cx: &mut Context<Self>) {
        self.select(desk, cx);
        let n = self.office.desks.get(desk).map_or(0, |d| d.terminals.len());
        if t < n {
            let before = self.shown();
            self.view = DeskView::Panes;
            self.term = t;
            self.on_term = true;
            self.left(before);
            cx.notify();
        }
    }

    /// The pane you clicked into: its tab becomes the open one.
    pub fn focus_pane(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some((d, m)) = self.office.find_agent(id) {
            self.select_agent(d, m, cx);
        } else if let Some((d, t)) = self.office.find_terminal(id) {
            self.select_term(d, t, cx);
        }
    }

    /// The open agent and a terminal side by side.
    pub fn toggle_split(&mut self, cx: &mut Context<Self>) {
        let before = self.shown();
        self.view = DeskView::Panes;
        self.split = !self.split;
        self.left(before);
        cx.notify();
    }

    /// Open the office, or fold it into the list or the rail (D21, D44). Remembered.
    pub fn set_fold(&mut self, fold: Fold, cx: &mut Context<Self>) {
        self.office.settings.office_fold = fold;
        self.save();
        cx.notify();
    }

    /// The folded list: desks under their floor's name, or one list (D44).
    pub fn toggle_group_floors(&mut self, cx: &mut Context<Self>) {
        self.office.settings.group_floors = !self.office.settings.group_floors;
        self.save();
        cx.notify();
    }

    /// Agents that were on screen and no longer are have been seen: a done
    /// one becomes idle (SPEC §6), also when you only switch tabs.
    fn left(&mut self, before: Vec<String>) {
        let now = self.shown();
        for id in before.into_iter().filter(|id| !now.contains(id)) {
            self.seen(&id);
        }
    }

    pub fn agent_state(&self, id: &str) -> State {
        if !self.terminals.contains_key(id) {
            return State::NoSession;
        }
        self.records.get(id).map(|r| r.state).unwrap_or(State::Idle)
    }

    /// The most urgent state at a desk (SPEC §5), Claude in its terminals included (D36).
    pub fn desk_state(&self, desk: usize) -> State {
        self.office.desks.get(desk).map_or(State::NoSession, |d| {
            d.agents
                .iter()
                .map(|a| self.agent_state(&a.id))
                .chain(d.terminals.iter().filter_map(|t| self.claude_in(&t.id)))
                .max_by_key(|s| s.urgency())
                .unwrap_or(State::NoSession)
        })
    }

    /// The state of Claude started by hand in this terminal, if it runs there (D36).
    pub fn claude_in(&self, terminal: &str) -> Option<State> {
        self.shells.get(terminal)?.claude
    }

    /// Who sits at a desk, in seat order: agents with a live terminal, then
    /// terminals running Claude started by hand (D36). The office draws two.
    pub fn seat_ids(&self, desk: usize) -> Vec<String> {
        let Some(d) = self.office.desks.get(desk) else { return vec![] };
        d.agents
            .iter()
            .filter(|a| self.terminals.contains_key(&a.id))
            .map(|a| a.id.clone())
            .chain(d.terminals.iter().filter(|t| self.claude_in(&t.id).is_some()).map(|t| t.id.clone()))
            .collect()
    }

    /// Claude Code's status in a terminal changed (D36). Moving into "needs
    /// you" or "done" is worth telling you about, as for an agent.
    fn claude_status(&mut self, terminal: &TerminalId, status: Option<&str>, cx: &mut Context<Self>) {
        let Some(id) = self.shell_of(terminal) else { return };
        let Some(shell) = self.shells.get_mut(&id) else { return };
        let was = shell.claude;
        shell.claude = status.map(State::from_claude_status);
        if shell.claude != was && matches!(shell.claude, Some(State::NeedsYou | State::Done)) {
            cx.emit(HqEvent::Alert(id));
        }
        cx.notify();
    }

    /// An agent, or Claude in a terminal, was on screen and no longer is:
    /// done becomes idle (SPEC §6).
    fn seen(&mut self, id: &str) {
        if let Some(rec) = self.records.get_mut(id) {
            *rec = next(rec, &Event::Seen);
        }
        if let Some(s) = self.shells.get_mut(id)
            && s.claude == Some(State::Done)
        {
            s.claude = Some(State::Idle);
        }
    }

    pub fn select(&mut self, desk: usize, cx: &mut Context<Self>) {
        if self.selected == Some(desk) {
            return;
        }
        // A done agent you looked at and left becomes idle (SPEC §6).
        for id in self.shown() {
            self.seen(&id);
        }
        self.selected = Some(desk);
        self.active = 0;
        self.on_term = false;
        self.term = 0;
        self.split = false;
        self.view = DeskView::Panes;
        self.floor = self.floor_of(desk);
        self.notice = None;
        self.refresh_git(cx);
        cx.notify();
    }

    /// Yes or No from the office to an agent's permission question (E3,
    /// D37). Its waiting hook picks the answer up and tells Claude. The
    /// agent counts as working again at once; its next hook confirms.
    pub fn answer(&mut self, agent: &str, allow: bool, cx: &mut Context<Self>) {
        let Some(rec) = self.records.get_mut(agent) else { return };
        let Some(ask) = rec.ask.take().filter(|_| rec.state == State::NeedsYou) else { return };
        rec.state = State::Working;
        rec.waiting = None;
        let (paths, id) = (self.paths.clone(), agent.to_string());
        let answer = codes_hq_model::Answer { key: ask.key, allow };
        cx.background_executor()
            .spawn(async move {
                if let Err(e) = codes_hq_model::files::write_answer(&paths, &id, &answer) {
                    log::error!("answering {id}: {e}");
                }
            })
            .detach();
        cx.notify();
    }

    pub fn typed(&mut self, agent: &str, cx: &mut Context<Self>) {
        if let Some(rec) = self.records.get_mut(agent)
            && rec.state == State::NeedsYou
        {
            *rec = next(rec, &Event::Typed);
            cx.notify();
        }
    }

    pub fn start(&mut self, desk: usize, account: String, cx: &mut Context<Self>) {
        let Some(backend) = self.backend() else { return };
        let Some(folder) = self.office.desks.get(desk).map(|d| d.path.clone()) else { return };
        let Some(acct) = self.config.accounts.get(&account).cloned() else {
            self.notice = Some(format!("no account {account:?} in config.toml"));
            return;
        };
        let seats = self.office.desks[desk].agents.len();
        if self.starting.contains(&folder) || self.missing.contains(&folder) || seats >= codes_hq_model::office::MAX_AGENTS_PER_DESK {
            return;
        }
        let id = new_agent_id(&self.office.agent_ids());
        let mut spec = agents::start_spec(&acct, &folder, &id, &self.paths);
        spec.labels.insert("account".into(), account.clone());
        // A second agent works in its own copy unless you chose the same
        // folder. Whether it's a git repo is checked again just before the
        // start, off the UI thread, so a slow first check can't skip it.
        let joining = seats > 0;
        let want_copy = joining && self.own_copy && self.git.get(&folder) != Some(&false);
        let copy_name = agents::worktree_name(&self.office.desks[desk].name(), &id);
        let program = acct.program;
        self.starting.push(folder.clone());
        self.notice = None;
        cx.notify();
        let task = cx.spawn(async move |this, cx| {
            let f = folder.clone();
            let (result, worktree) = cx
                .background_executor()
                .spawn(async move {
                    let worktree = (want_copy && agents::is_git_repo(&f)).then_some(copy_name);
                    if let Some(name) = &worktree {
                        if program.makes_own_worktree() {
                            agents::add_worktree(&mut spec, name);
                        } else {
                            // The office makes the copy for programs that can't (D39).
                            let dir = agents::worktree_dir(&f, name);
                            if let Err(e) = crate::git::add_worktree(&f, &dir, name) {
                                return (Err(format!("its own copy: {e}")), None);
                            }
                            agents::start_in_worktree(&mut spec, &f, name);
                        }
                    }
                    if joining {
                        eprintln!("codes-hq: second agent {:?}", spec.argv);
                    }
                    (backend.start(spec).map_err(|e| e.to_string()), worktree)
                })
                .await;
            let _ = this.update(cx, |hq, cx| {
                hq.starting.retain(|f| *f != folder);
                match result {
                    Ok(terminal) => {
                        // By folder: the desk may have moved while it started.
                        let d = hq.office.add_desk(folder.clone());
                        let before = hq.shown();
                        let desk = &mut hq.office.desks[d];
                        desk.last_account = Some(account.clone());
                        desk.agents.push(AgentSlot { id: id.clone(), account, avatar: None, worktree });
                        // The one who just joined is the one you see, also
                        // when Files, Changes or a terminal was open (D47).
                        if hq.selected == Some(d) {
                            hq.active = hq.office.desks[d].agents.len() - 1;
                            hq.view = DeskView::Panes;
                            hq.on_term = false;
                            hq.left(before);
                        }
                        hq.terminals.insert(id.clone(), terminal);
                        let name = hq.office.desks[d].name();
                        let second = DEMO_SECOND.iter().find(|x| x.0 == name);
                        let state = match (hq.demo, joining) {
                            (false, _) => State::Idle,
                            (true, false) => demo_entry(&name).map_or(State::Idle, |x| x.2),
                            (true, true) => second.map_or(State::Idle, |x| x.2),
                        };
                        let ask = if hq.demo && !joining && state == State::NeedsYou { demo_ask(&name) } else { None };
                        hq.records.insert(id, AgentRecord { state, ask, ..Default::default() });
                        hq.save();
                        if hq.demo && !joining && let Some((_, acct, _)) = second {
                            // `starting` is cleared above, so the second can start now.
                            hq.start(d, acct.to_string(), cx);
                        }
                    }
                    Err(e) => hq.notice = Some(format!("Could not start {}: {e}", acct.command.join(" "))),
                }
                cx.notify();
            });
        });
        task.detach();
    }

    /// Ends the program; the desk stays (SPEC §7).
    pub fn end_session(&mut self, agent: String, cx: &mut Context<Self>) {
        let (Some(backend), Some(terminal)) = (self.backend(), self.terminals.get(&agent).cloned()) else { return };
        let task = cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { backend.end(&terminal) }).await;
            let _ = this.update(cx, |hq, cx| {
                match result {
                    Ok(()) => hq.forget_agent(&agent),
                    Err(e) => hq.notice = Some(format!("Could not end the session: {e}")),
                }
                cx.notify();
            });
        });
        task.detach();
    }

    /// Opens a terminal at a desk (D19): your shell, or `command`. It runs
    /// in `worktree` (an agent's own copy) when given, else the desk folder.
    pub fn start_terminal(&mut self, desk: usize, command: Option<String>, worktree: Option<String>, cx: &mut Context<Self>) {
        let Some(backend) = self.backend() else { return };
        let Some(d) = self.office.desks.get(desk) else { return };
        if d.terminals.len() >= MAX_TERMINALS_PER_DESK || self.missing.contains(&d.path) {
            return;
        }
        let path = d.path.clone();
        let folder = worktree.as_deref().map_or(path.clone(), |w| agents::worktree_dir(&path, w));
        let command = command.map(|c| c.trim().to_string()).filter(|c| !c.is_empty());
        let shell = command.is_none();
        let id = new_agent_id(&self.office.agent_ids());
        let spec = agents::terminal_spec(&folder, &id, command.as_deref(), worktree.as_deref());
        self.notice = None;
        let task = cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { backend.start(spec) }).await;
            let _ = this.update(cx, |hq, cx| {
                match result {
                    Ok(terminal) => {
                        let d = hq.office.add_desk(path);
                        hq.office.desks[d].terminals.push(TermSlot { id: id.clone(), command, worktree });
                        hq.shells.insert(id, Shell { terminal, exit: None, claude: None });
                        if hq.selected == Some(d) {
                            let before = hq.shown();
                            hq.term = hq.office.desks[d].terminals.len() - 1;
                            hq.on_term = !hq.split;
                            // A shell you opened (D43): the new shell's tab is the one open.
                            if shell {
                                hq.view = DeskView::Panes;
                            }
                            hq.left(before);
                        }
                        hq.save();
                    }
                    Err(e) => hq.notice = Some(format!("Could not open a terminal: {e}")),
                }
                cx.notify();
            });
        });
        task.detach();
    }

    /// Runs a terminal's command again in a fresh terminal, same tab.
    pub fn run_again(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(backend) = self.backend() else { return };
        let Some((d, t)) = self.office.find_terminal(&id) else { return };
        let desk = &self.office.desks[d];
        let slot = desk.terminals[t].clone();
        let folder = slot.worktree.as_deref().map_or(desk.path.clone(), |w| agents::worktree_dir(&desk.path, w));
        let spec = agents::terminal_spec(&folder, &id, slot.command.as_deref(), slot.worktree.as_deref());
        // A second click while it starts would run it twice.
        if !self.restarting.insert(id.clone()) {
            return;
        }
        let old = self.shells.get(&id).map(|s| s.terminal.clone());
        let again = backend.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    if let Some(old) = old {
                        let _ = again.end(&old);
                    }
                    again.start(spec)
                })
                .await;
            let _ = this.update(cx, |hq, cx| {
                hq.restarting.remove(&id);
                match result {
                    // Its tab was closed meanwhile: nothing would show it.
                    Ok(terminal) if hq.office.find_terminal(&id).is_none() => {
                        cx.background_executor()
                            .spawn(async move {
                                if let Err(e) = backend.end(&terminal) {
                                    log::error!("ending {terminal}: {e}");
                                }
                            })
                            .detach();
                    }
                    Ok(terminal) => {
                        hq.shells.insert(id, Shell { terminal, exit: None, claude: None });
                    }
                    Err(e) => hq.notice = Some(format!("Could not run it again: {e}")),
                }
                cx.notify();
            });
        });
        task.detach();
    }

    /// Ends a terminal's program and closes its tab. Only this, or `exit`
    /// in a shell, ever ends a terminal.
    pub fn close_terminal(&mut self, id: String, cx: &mut Context<Self>) {
        let backend = self.backend();
        let terminal = self.shells.get(&id).map(|s| s.terminal.clone());
        let task = cx.spawn(async move |this, cx| {
            if let (Some(backend), Some(terminal)) = (backend, terminal) {
                // Already gone is fine: the tab closes either way.
                let _ = cx.background_executor().spawn(async move { backend.end(&terminal) }).await;
            }
            let _ = this.update(cx, |hq, cx| {
                hq.shells.remove(&id);
                if let Some((d, t)) = hq.office.find_terminal(&id) {
                    hq.office.desks[d].terminals.remove(t);
                    if hq.selected == Some(d) {
                        let left = hq.office.desks[d].terminals.len();
                        if hq.term >= t && hq.term > 0 {
                            hq.term -= 1;
                        }
                        if left == 0 {
                            hq.on_term = false;
                            hq.split = false;
                        }
                    }
                }
                hq.save();
                cx.notify();
            });
        });
        task.detach();
    }

    /// The accent colour of a desk, by its order.
    pub fn accent(&self, desk: usize) -> u32 {
        theme::ACCENTS[desk % theme::ACCENTS.len()]
    }

    /// A face for the panels (its first frame), loaded in the background.
    pub fn face(&mut self, avatar: &str, account: &str, mood: &str, accent: u32, cx: &mut Context<Self>) -> Option<Arc<Loaded>> {
        self.sprite(ImageKey::Sheet { name: format!("{avatar}_{account}_{mood}"), accent, lying: false }, cx)
    }

    /// A pixel character enlarged `n` times (for the panels in pixel style).
    pub fn face_px(&mut self, avatar: &str, account: &str, mood: &str, accent: u32, n: u32, cx: &mut Context<Self>) -> Option<Arc<Loaded>> {
        self.sprite(ImageKey::PixelSheet { name: format!("{avatar}_{account}_{mood}"), accent, n, lying: false }, cx)
    }

    fn sprite(&mut self, key: ImageKey, cx: &mut Context<Self>) -> Option<Arc<Loaded>> {
        // Faces only ever show their first frame.
        images::get(ImageKey::Still(Box::new(key)), cx.entity_id(), cx)
    }
}
