//! Agent states and the one function that changes them: [`next`].
//! The rules are the table in docs/ARCHITECTURE.md "Agent states".

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What an agent is doing, as the office shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    NoSession,
    Idle,
    Working,
    NeedsYou,
    Done,
}

impl State {
    /// Higher is more urgent: a desk shows its most urgent agent (SPEC §5).
    pub fn urgency(self) -> u8 {
        match self {
            State::NoSession => 0,
            State::Idle => 1,
            State::Working => 2,
            State::Done => 3,
            State::NeedsYou => 4,
        }
    }

    /// Claude Code's own status word (OSC 7501, through herdr-core) as a
    /// state, for Claude started by hand in a desk's terminal (D36). It has
    /// no hooks, so "blocked" is the only way it says it needs you.
    pub fn from_claude_status(word: &str) -> State {
        match word {
            "working" => State::Working,
            "blocked" => State::NeedsYou,
            "done" => State::Done,
            _ => State::Idle,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            State::NoSession => "no session",
            State::Idle => "idle",
            State::Working => "working",
            State::NeedsYou => "needs you",
            State::Done => "done",
        }
    }
}

/// The last reported state of one agent: `agents/<id>.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRecord {
    pub state: State,
    /// First line of the last prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// While "needs you": what it wants (`Bash: rm -rf build`) or the error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// While "needs you": a yes/no permission question the office can
    /// answer (E3, D37). Gone as soon as it isn't waiting any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<Ask>,
    /// The permission question it waits on. The app keeps it after you
    /// answered, so the same question can't come back ([`reread`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asking: Option<Asking>,
    /// When the last hook event was applied, in ms since the epoch.
    #[serde(default)]
    pub updated_ms: u64,
}

/// Which permission question an agent waits on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asking {
    /// When it was asked: the same command asked again is a new question.
    pub ms: u64,
    /// The tool and what it touches, `Bash: npm test`.
    pub what: String,
}

/// A permission question with a yes/no answer (E3, D37): "Run npm test?".
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    /// One per question: the hook sets it (start time and process id), and
    /// an answer counts only with the same key.
    pub key: String,
    /// "Run", "Edit", "Write", "Fetch", "Search for" or "Use <tool>".
    pub verb: String,
    /// What it runs or touches, whole: never cut short (E3).
    pub full: String,
}

/// Longer than this and the office doesn't offer Yes: open the desk.
pub const MAX_ASK: usize = 8000;

/// Tools whose question isn't a yes/no: Claude asks you something, or
/// wants a plan approved. They open the desk.
const NOT_YES_NO: &[&str] = &["AskUserQuestion", "ExitPlanMode"];

impl Ask {
    /// The question for a `PermissionRequest`, or `None` when the office
    /// shouldn't answer it. The key is left empty for the hook to fill.
    pub fn of(tool: &str, input: Option<&Value>) -> Option<Self> {
        if NOT_YES_NO.contains(&tool) {
            return None;
        }
        let input = input?;
        let s = |k: &str| input.get(k).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty());
        let (verb, full) = match tool {
            "Bash" => ("Run".to_string(), s("command")?.to_string()),
            "Edit" | "MultiEdit" | "NotebookEdit" => ("Edit".to_string(), s("file_path").or(s("notebook_path"))?.to_string()),
            "Write" => ("Write".to_string(), s("file_path")?.to_string()),
            "WebFetch" => ("Fetch".to_string(), s("url")?.to_string()),
            "WebSearch" => ("Search for".to_string(), s("query")?.to_string()),
            _ => (format!("Use {tool}"), serde_json::to_string(input).ok()?),
        };
        (full.chars().count() <= MAX_ASK).then(|| Ask { key: String::new(), verb, full })
    }

    /// Fits on the waiting line: one line of at most 60 characters (E3).
    pub fn is_short(&self) -> bool {
        !self.full.contains('\n') && self.full.chars().count() <= 60
    }
}

/// The office's answer to one question: `answers/<agent>.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub key: String,
    pub allow: bool,
}

impl Answer {
    /// What the `PermissionRequest` hook prints for Claude Code.
    pub fn hook_output(&self) -> String {
        let decision = if self.allow {
            serde_json::json!({"behavior": "allow"})
        } else {
            serde_json::json!({"behavior": "deny", "message": "Declined from Codes HQ."})
        };
        serde_json::json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": decision}}).to_string()
    }
}

/// One Claude Code hook call, reduced to what the rules need.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookEvent {
    pub ms: u64,
    pub kind: HookKind,
    /// The event came from a subagent (`agent_id` was set).
    pub subagent: bool,
    pub session_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HookKind {
    SessionStart,
    UserPromptSubmit { prompt: String },
    /// `PostToolUse` or `PostToolUseFailure`. `what` is as in [`Asking`];
    /// `None` when the event names no tool (OpenCode: "it was answered").
    ToolDone { what: Option<String> },
    PermissionRequest { what: String, ask: Option<Ask> },
    /// `permission_prompt`, `agent_needs_input` or `elicitation_dialog`.
    /// Only the first is about the `PermissionRequest` before it (`permission`).
    NeedsInput { message: Option<String>, permission: bool },
    /// `Notification` with `idle_prompt`.
    IdlePrompt,
    Stop,
    StopFailure { error: String },
    /// `reason` is Claude Code's: `clear`, `resume`, `logout`, `prompt_input_exit`, `other`.
    SessionEnd { reason: String },
}

/// Anything that can change an agent's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Hook(HookEvent),
    /// herdr-core says the program ended.
    Finished,
    /// You viewed a done agent and moved on (decided by the app).
    Seen,
    /// You typed in its terminal (decided by the app).
    Typed,
}

const MAX_TEXT: usize = 200;

fn first_line(s: &str) -> String {
    let line = s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    clip(line)
}

fn clip(s: &str) -> String {
    if s.chars().count() <= MAX_TEXT {
        return s.to_string();
    }
    let mut out: String = s.chars().take(MAX_TEXT - 1).collect();
    out.push('…');
    out
}

/// A tool call in one line: `Bash: npm test`, or only the tool's name.
fn tool_call(tool: &str, input: Option<&Value>) -> String {
    let detail = ["command", "file_path", "url", "pattern"].iter().find_map(|k| input?.get(*k)?.as_str()).map(first_line);
    match detail {
        Some(d) => clip(&format!("{tool}: {d}")),
        None => tool.to_string(),
    }
}

impl HookEvent {
    /// Reads the JSON Claude Code passes on stdin. `None` for events the
    /// rules don't use, so the caller can skip writing anything.
    pub fn parse(v: &Value, ms: u64) -> Option<Self> {
        let s = |k: &str| v.get(k).and_then(Value::as_str);
        let kind = match s("hook_event_name")? {
            "SessionStart" => HookKind::SessionStart,
            "UserPromptSubmit" => HookKind::UserPromptSubmit { prompt: first_line(s("prompt").unwrap_or("")) },
            "PostToolUse" | "PostToolUseFailure" => HookKind::ToolDone { what: s("tool_name").map(|t| tool_call(t, v.get("tool_input"))) },
            "PermissionRequest" => {
                let input = v.get("tool_input");
                let tool = s("tool_name").unwrap_or("a tool");
                HookKind::PermissionRequest { what: tool_call(tool, input), ask: Ask::of(tool, input) }
            }
            "Notification" => match s("notification_type")? {
                t @ ("permission_prompt" | "agent_needs_input" | "elicitation_dialog") => {
                    HookKind::NeedsInput { message: s("message").map(first_line), permission: t == "permission_prompt" }
                }
                "idle_prompt" => HookKind::IdlePrompt,
                _ => return None,
            },
            "Stop" => HookKind::Stop,
            "StopFailure" => {
                let error = s("error_details").or(s("error")).unwrap_or("Claude stopped with an error");
                HookKind::StopFailure { error: first_line(error) }
            }
            "SessionEnd" => HookKind::SessionEnd { reason: s("reason").unwrap_or("other").to_string() },
            _ => return None,
        };
        Some(Self {
            ms,
            kind,
            subagent: v.get("agent_id").is_some_and(|a| !a.is_null()),
            session_id: s("session_id").map(String::from),
        })
    }
}

/// What the app keeps when the record it holds (`had`) is read again. A
/// hook that gave up only removes its question: the app may know better by
/// now (you answered in the terminal), so only the buttons go. A question
/// you already answered stays answered: the hooks can't see a "no" typed in
/// the terminal, so their record still waits on it.
pub fn reread(had: Option<&AgentRecord>, read: AgentRecord) -> AgentRecord {
    match had {
        Some(had) if read.ask.is_none() && had.updated_ms == read.updated_ms => AgentRecord { ask: None, ..had.clone() },
        Some(had) if read.state == State::NeedsYou && had.state != State::NeedsYou && had.asking.is_some() && had.asking == read.asking => {
            AgentRecord { state: State::Working, waiting: None, ask: None, ..read }
        }
        _ => read,
    }
}

/// The state after `event`. Pure: the same inputs always give the same output.
pub fn next(rec: &AgentRecord, event: &Event) -> AgentRecord {
    let mut out = rec.clone();
    match event {
        Event::Finished => {
            out.state = State::NoSession;
            out.waiting = None;
        }
        Event::Seen => {
            if rec.state == State::Done {
                out.state = State::Idle;
            }
        }
        Event::Typed => {
            if rec.state == State::NeedsYou {
                out.state = State::Working;
                out.waiting = None;
            }
        }
        Event::Hook(h) => {
            // An older event never replaces a newer one.
            if h.ms < rec.updated_ms {
                return out;
            }
            // Subagents report their own turns; only their permission
            // questions concern you, and the tool that ends one.
            let asked = |what: &Option<String>| rec.asking.as_ref().map(|a| &a.what) == what.as_ref();
            let answers = matches!(&h.kind, HookKind::ToolDone { what: what @ Some(_) } if asked(what));
            if h.subagent && !answers && !matches!(h.kind, HookKind::PermissionRequest { .. }) {
                return out;
            }
            out.updated_ms = h.ms;
            if h.session_id.is_some() {
                out.session_id.clone_from(&h.session_id);
            }
            match &h.kind {
                HookKind::SessionStart => {
                    // It also fires after a compaction, in the middle of work.
                    if rec.state != State::Working {
                        out.state = State::Idle;
                        out.waiting = None;
                    }
                }
                HookKind::UserPromptSubmit { prompt } => {
                    out.state = State::Working;
                    out.waiting = None;
                    if !prompt.is_empty() {
                        out.task = Some(prompt.clone());
                    }
                }
                HookKind::ToolDone { what } => {
                    // Tools can run side by side: another one finishing
                    // doesn't answer the question.
                    let other = rec.asking.is_some() && what.is_some() && !answers;
                    if rec.state == State::NeedsYou && !other {
                        out.state = State::Working;
                        out.waiting = None;
                    }
                }
                HookKind::PermissionRequest { what, ask } => {
                    out.state = State::NeedsYou;
                    out.ask.clone_from(ask);
                    out.asking = Some(Asking { ms: h.ms, what: what.clone() });
                    out.waiting = Some(what.clone());
                }
                HookKind::NeedsInput { message, permission } => {
                    out.state = State::NeedsYou;
                    // A new question of its own, not the one asked before.
                    if !permission && rec.asking.is_some() {
                        (out.asking, out.ask, out.waiting) = (None, None, None);
                    }
                    // Keep the more useful text from a PermissionRequest.
                    if rec.state != State::NeedsYou || out.waiting.is_none() {
                        out.waiting.clone_from(message);
                    }
                }
                HookKind::IdlePrompt => {
                    // Cleans up after you interrupt Claude, when no Stop comes.
                    if rec.state == State::Working {
                        out.state = State::Idle;
                    }
                }
                HookKind::Stop => {
                    out.state = State::Done;
                    out.waiting = None;
                }
                HookKind::StopFailure { error } => {
                    out.state = State::NeedsYou;
                    out.waiting = Some(error.clone());
                    (out.asking, out.ask) = (None, None);
                }
                HookKind::SessionEnd { reason } => {
                    // /clear and /resume start a new session in the same
                    // program; any other end means the program is leaving.
                    if reason != "clear" && reason != "resume" {
                        out.state = State::NoSession;
                        out.waiting = None;
                    }
                }
            }
        }
    }
    // A question only stands while it waits for you (E3).
    if out.state != State::NeedsYou {
        out.ask = None;
        if *event != Event::Typed {
            out.asking = None;
        }
    }
    out
}

/// The one line under a waiting agent (SPEC §9): what it wants to run,
/// or its task once it's done.
pub fn waiting_line(rec: &AgentRecord) -> Option<String> {
    match rec.state {
        State::NeedsYou => rec.waiting.as_deref().map(|w| match w.split_once(": ") {
            Some(("Bash", cmd)) => format!("Wants to run {cmd}"),
            Some((tool, what)) if !tool.contains(' ') => format!("Wants to use {tool}: {what}"),
            _ if !w.contains(' ') => format!("Wants to use {w}"),
            _ => w.to_string(),
        }),
        State::Done => rec.task.clone(),
        _ => None,
    }
}

/// "kite needs you", "bakery agent 2 is done".
pub fn waiting_title(desk: &str, agent_number: Option<usize>, state: State) -> String {
    let who = match agent_number {
        Some(n) => format!("{desk} agent {n}"),
        None => desk.to_string(),
    };
    match state {
        State::NeedsYou => format!("{who} needs you"),
        State::Done => format!("{who} is done"),
        _ => who,
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn waiting_lines() {
        let mut r = AgentRecord { state: State::NeedsYou, waiting: Some("Bash: npm test".into()), ..Default::default() };
        assert_eq!(waiting_line(&r).as_deref(), Some("Wants to run npm test"));
        r.waiting = Some("Edit: src/main.rs".into());
        assert_eq!(waiting_line(&r).as_deref(), Some("Wants to use Edit: src/main.rs"));
        r.waiting = Some("WebSearch".into());
        assert_eq!(waiting_line(&r).as_deref(), Some("Wants to use WebSearch"));
        r.waiting = Some("Claude needs your permission to use Bash".into());
        assert_eq!(waiting_line(&r).as_deref(), Some("Claude needs your permission to use Bash"));
        let d = AgentRecord { state: State::Done, task: Some("Sort the ticket list".into()), ..Default::default() };
        assert_eq!(waiting_line(&d).as_deref(), Some("Sort the ticket list"));
        assert_eq!(waiting_line(&AgentRecord { state: State::Working, ..Default::default() }), None);
    }

    #[test]
    fn waiting_titles() {
        assert_eq!(waiting_title("kite", None, State::NeedsYou), "kite needs you");
        assert_eq!(waiting_title("bakery", Some(2), State::Done), "bakery agent 2 is done");
    }
    use super::*;
    use serde_json::json;

    fn rec(state: State) -> AgentRecord {
        AgentRecord { state, updated_ms: 100, ..Default::default() }
    }

    fn hook(v: Value) -> Event {
        Event::Hook(HookEvent::parse(&v, 200).expect("parses"))
    }

    fn after(state: State, ev: &Event) -> AgentRecord {
        next(&rec(state), ev)
    }

    // Row: SessionStart → idle, unless already working.
    #[test]
    fn session_start_is_idle() {
        let ev = hook(json!({"hook_event_name":"SessionStart","source":"startup","session_id":"s1"}));
        let r = after(State::NoSession, &ev);
        assert_eq!(r.state, State::Idle);
        assert_eq!(r.session_id.as_deref(), Some("s1"));
        assert_eq!(after(State::Done, &ev).state, State::Idle);
    }

    #[test]
    fn session_start_keeps_working_after_compaction() {
        let ev = hook(json!({"hook_event_name":"SessionStart","source":"compact"}));
        assert_eq!(after(State::Working, &ev).state, State::Working);
    }

    // Row: UserPromptSubmit → working, first line of the prompt is the task.
    #[test]
    fn prompt_is_working_with_task() {
        let ev = hook(json!({"hook_event_name":"UserPromptSubmit","prompt":"\n  Fix the login bug\nand add a test"}));
        let r = after(State::Idle, &ev);
        assert_eq!(r.state, State::Working);
        assert_eq!(r.task.as_deref(), Some("Fix the login bug"));
    }

    #[test]
    fn long_prompt_is_clipped() {
        let ev = hook(json!({"hook_event_name":"UserPromptSubmit","prompt":"x".repeat(500)}));
        let task = after(State::Idle, &ev).task.unwrap();
        assert_eq!(task.chars().count(), MAX_TEXT);
        assert!(task.ends_with('…'));
    }

    // Row: PostToolUse, PostToolUseFailure → working, if it was "needs you".
    #[test]
    fn tool_done_resumes_from_needs_you() {
        for name in ["PostToolUse", "PostToolUseFailure"] {
            let ev = hook(json!({"hook_event_name":name,"tool_name":"Bash"}));
            let mut waiting = rec(State::NeedsYou);
            waiting.waiting = Some("Bash: ls".into());
            let r = next(&waiting, &ev);
            assert_eq!(r.state, State::Working, "{name}");
            assert_eq!(r.waiting, None);
            assert_eq!(after(State::Working, &ev).state, State::Working, "{name}");
            assert_eq!(after(State::Done, &ev).state, State::Done, "{name}");
        }
    }

    #[test]
    fn a_withdrawn_question_keeps_what_the_app_knows() {
        let ask = Some(Ask { key: "1".into(), ..Default::default() });
        let disk = AgentRecord { state: State::NeedsYou, ask: None, updated_ms: 100, ..Default::default() };
        // Answered in the terminal: stays working.
        assert_eq!(reread(Some(&rec(State::Working)), disk.clone()).state, State::Working);
        // Still waiting: stays so, without buttons.
        let waiting = AgentRecord { ask, ..disk.clone() };
        assert_eq!(reread(Some(&waiting), disk.clone()), disk);
        // A newer event always counts.
        let newer = AgentRecord { updated_ms: 101, ..disk };
        assert_eq!(reread(Some(&rec(State::Working)), newer.clone()), newer);
    }

    // Row: PermissionRequest → needs you, with tool and command.
    #[test]
    fn permission_request_needs_you() {
        let ev = hook(json!({"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"rm -rf build\necho hi"}}));
        let r = after(State::Working, &ev);
        assert_eq!(r.state, State::NeedsYou);
        assert_eq!(r.waiting.as_deref(), Some("Bash: rm -rf build"));
    }

    #[test]
    fn permission_request_without_detail_names_the_tool() {
        let ev = hook(json!({"hook_event_name":"PermissionRequest","tool_name":"WebSearch","tool_input":{}}));
        assert_eq!(after(State::Working, &ev).waiting.as_deref(), Some("WebSearch"));
    }

    // Row: Notification permission_prompt / agent_needs_input / elicitation_dialog → needs you.
    #[test]
    fn notifications_that_need_you() {
        for t in ["permission_prompt", "agent_needs_input", "elicitation_dialog"] {
            let ev = hook(json!({"hook_event_name":"Notification","notification_type":t,"message":"Claude needs your permission"}));
            let r = after(State::Working, &ev);
            assert_eq!(r.state, State::NeedsYou, "{t}");
            assert_eq!(r.waiting.as_deref(), Some("Claude needs your permission"), "{t}");
        }
    }

    #[test]
    fn notification_keeps_permission_detail() {
        let mut r = rec(State::NeedsYou);
        r.waiting = Some("Bash: make".into());
        let ev = hook(json!({"hook_event_name":"Notification","notification_type":"permission_prompt","message":"Claude needs your permission to use Bash"}));
        assert_eq!(next(&r, &ev).waiting.as_deref(), Some("Bash: make"));
    }

    #[test]
    fn other_notifications_are_ignored() {
        let v = json!({"hook_event_name":"Notification","notification_type":"auth_success"});
        assert_eq!(HookEvent::parse(&v, 1), None);
    }

    // Row: Notification idle_prompt → idle, only if it was working.
    #[test]
    fn idle_prompt_after_interrupt() {
        let ev = hook(json!({"hook_event_name":"Notification","notification_type":"idle_prompt"}));
        assert_eq!(after(State::Working, &ev).state, State::Idle);
        assert_eq!(after(State::Done, &ev).state, State::Done);
        assert_eq!(after(State::NeedsYou, &ev).state, State::NeedsYou);
    }

    // Row: Stop → done.
    #[test]
    fn stop_is_done() {
        let ev = hook(json!({"hook_event_name":"Stop","last_assistant_message":"pong"}));
        assert_eq!(after(State::Working, &ev).state, State::Done);
    }

    // Row: StopFailure → needs you, with the error as the text.
    #[test]
    fn stop_failure_needs_you_with_error() {
        let ev = hook(json!({"hook_event_name":"StopFailure","error":"rate_limit"}));
        let r = after(State::Working, &ev);
        assert_eq!(r.state, State::NeedsYou);
        assert_eq!(r.waiting.as_deref(), Some("rate_limit"));
        let ev = hook(json!({"hook_event_name":"StopFailure","error":"unknown","error_details":"Overloaded, try again"}));
        assert_eq!(after(State::Working, &ev).waiting.as_deref(), Some("Overloaded, try again"));
    }

    // Row: herdr-core finished → no session.
    #[test]
    fn finished_is_no_session() {
        assert_eq!(after(State::Working, &Event::Finished).state, State::NoSession);
    }

    // Row: you viewed a done agent and moved on → idle.
    #[test]
    fn seen_done_becomes_idle() {
        assert_eq!(after(State::Done, &Event::Seen).state, State::Idle);
        assert_eq!(after(State::Working, &Event::Seen).state, State::Working);
    }

    // Row: you type while it needs you → working for now.
    #[test]
    fn typing_while_needed_is_working() {
        assert_eq!(after(State::NeedsYou, &Event::Typed).state, State::Working);
        assert_eq!(after(State::Idle, &Event::Typed).state, State::Idle);
        // …and a new PermissionRequest sets it back.
        let ev = hook(json!({"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"ls"}}));
        let r = next(&after(State::NeedsYou, &Event::Typed), &ev);
        assert_eq!(r.state, State::NeedsYou);
    }

    #[test]
    fn subagent_events_are_ignored() {
        let ev = hook(json!({"hook_event_name":"Stop","agent_id":"sub1"}));
        assert_eq!(after(State::Working, &ev).state, State::Working);
    }

    #[test]
    fn subagent_permission_still_needs_you() {
        let ev = hook(json!({"hook_event_name":"PermissionRequest","agent_id":"sub1","tool_name":"Bash","tool_input":{"command":"ls"}}));
        assert_eq!(after(State::Working, &ev).state, State::NeedsYou);
    }

    #[test]
    fn older_event_never_replaces_newer() {
        let old = Event::Hook(HookEvent::parse(&json!({"hook_event_name":"Stop"}), 50).unwrap());
        let r = after(State::Working, &old);
        assert_eq!(r.state, State::Working);
        assert_eq!(r.updated_ms, 100);
    }

    #[test]
    fn session_end_on_exit_but_not_on_clear() {
        let exit = hook(json!({"hook_event_name":"SessionEnd","reason":"prompt_input_exit"}));
        assert_eq!(after(State::Idle, &exit).state, State::NoSession);
        let clear = hook(json!({"hook_event_name":"SessionEnd","reason":"clear"}));
        assert_eq!(after(State::Idle, &clear).state, State::Idle);
    }

    #[test]
    fn unknown_events_are_ignored() {
        assert_eq!(HookEvent::parse(&json!({"hook_event_name":"PreToolUse"}), 1), None);
        assert_eq!(HookEvent::parse(&json!({}), 1), None);
    }

    #[test]
    fn record_round_trips_as_json() {
        let r = AgentRecord {
            state: State::NeedsYou,
            task: Some("Fix it".into()),
            waiting: Some("Bash: ls".into()),
            session_id: Some("s".into()),
            ask: Some(Ask { key: "1-2".into(), verb: "Run".into(), full: "ls".into() }),
            asking: Some(Asking { ms: 41, what: "Bash: ls".into() }),
            updated_ms: 42,
        };
        let text = serde_json::to_string(&r).unwrap();
        assert!(text.contains("\"needs_you\""));
        assert_eq!(serde_json::from_str::<AgentRecord>(&text).unwrap(), r);
    }

    #[test]
    fn urgency_order() {
        let mut v = [State::Idle, State::NeedsYou, State::NoSession, State::Done, State::Working];
        v.sort_by_key(|s| std::cmp::Reverse(s.urgency()));
        assert_eq!(v, [State::NeedsYou, State::Done, State::Working, State::Idle, State::NoSession]);
    }

    #[test]
    fn claude_status_words() {
        assert_eq!(State::from_claude_status("working"), State::Working);
        assert_eq!(State::from_claude_status("blocked"), State::NeedsYou);
        assert_eq!(State::from_claude_status("done"), State::Done);
        assert_eq!(State::from_claude_status("idle"), State::Idle);
        assert_eq!(State::from_claude_status("something-new"), State::Idle);
    }

    // E3: which permission questions the office may answer, and when they go.
    #[test]
    fn a_command_question_can_be_answered_until_it_moves_on() {
        let ev = hook(json!({"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"npm test"}}));
        let r = after(State::Working, &ev);
        let ask = r.ask.clone().expect("a yes/no question");
        assert_eq!((ask.verb.as_str(), ask.full.as_str(), ask.is_short()), ("Run", "npm test", true));
        // Answered (in the terminal or the office): the tool runs.
        let done = hook(json!({"hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"npm test"}}));
        assert_eq!(next(&r, &done).ask, None);
        // You typed in the terminal.
        assert_eq!(next(&r, &Event::Typed).ask, None);
        // The program ended.
        assert_eq!(next(&r, &Event::Finished).ask, None);
        // A permission_prompt notification after it keeps the question.
        let note = hook(json!({"hook_event_name":"Notification","notification_type":"permission_prompt","message":"Claude needs your permission"}));
        assert_eq!(next(&r, &note).ask, r.ask);
    }

    #[test]
    fn only_the_tool_asked_about_ends_the_question() {
        let install = json!({"command":"npm install"});
        let ask = |ms| Event::Hook(HookEvent::parse(&json!({"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":install}), ms).unwrap());
        let done = |v: Value| Event::Hook(HookEvent::parse(&v, 300).unwrap());
        let r = next(&rec(State::Working), &ask(200));
        // A read that ran beside it finishes: still waiting, with its buttons.
        let read = done(json!({"hook_event_name":"PostToolUse","tool_name":"Read","tool_input":{"file_path":"/a"}}));
        let after = next(&r, &read);
        assert_eq!((after.state, after.waiting.as_deref(), after.ask.is_some()), (State::NeedsYou, Some("Bash: npm install"), true));
        // The command itself, also in a subagent, and OpenCode's nameless event.
        for v in [
            json!({"hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":install}),
            json!({"hook_event_name":"PostToolUse","agent_id":"s","tool_name":"Bash","tool_input":install}),
            json!({"hook_event_name":"PostToolUse"}),
        ] {
            let r = next(&r, &done(v));
            assert_eq!((r.state, r.asking), (State::Working, None));
        }
        // "No" in the terminal: no hook says so, and the next tool must not
        // bring the question back. Asking the same thing again does.
        let typed = next(&r, &Event::Typed);
        assert_eq!(typed.state, State::Working);
        assert_eq!(reread(Some(&typed), after.clone()).state, State::Working);
        assert_eq!(reread(Some(&typed), next(&after, &ask(400))).state, State::NeedsYou);
        // So does a question of another kind.
        let form = Event::Hook(HookEvent::parse(&json!({"hook_event_name":"Notification","notification_type":"elicitation_dialog","message":"Pick one"}), 400).unwrap());
        let r = reread(Some(&typed), next(&after, &form));
        assert_eq!((r.state, r.waiting.as_deref(), r.ask), (State::NeedsYou, Some("Pick one"), None));
    }

    #[test]
    fn long_commands_are_kept_whole() {
        let cmd = format!("npm run migrate -- {}\necho done", "x".repeat(300));
        let ev = hook(json!({"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":cmd}}));
        let ask = after(State::Working, &ev).ask.unwrap();
        assert_eq!(ask.full, cmd);
        assert!(!ask.is_short());
        let huge = "y".repeat(MAX_ASK + 1);
        assert_eq!(Ask::of("Bash", Some(&json!({"command": huge}))), None);
    }

    #[test]
    fn questions_and_plans_open_the_desk() {
        for tool in ["AskUserQuestion", "ExitPlanMode"] {
            let ev = hook(json!({"hook_event_name":"PermissionRequest","tool_name":tool,"tool_input":{"questions":[]}}));
            let r = after(State::Working, &ev);
            assert_eq!((r.state, r.ask), (State::NeedsYou, None), "{tool}");
        }
        assert_eq!(Ask::of("Bash", None), None);
        assert_eq!(Ask::of("Bash", Some(&json!({"command": "  "}))), None);
    }

    #[test]
    fn other_tools_say_what_they_touch() {
        let ask = |tool: &str, input: Value| Ask::of(tool, Some(&input)).map(|a| (a.verb, a.full));
        assert_eq!(ask("Edit", json!({"file_path":"src/a.rs"})), Some(("Edit".into(), "src/a.rs".into())));
        assert_eq!(ask("Write", json!({"file_path":"b.md"})), Some(("Write".into(), "b.md".into())));
        assert_eq!(ask("WebFetch", json!({"url":"https://x.dev"})), Some(("Fetch".into(), "https://x.dev".into())));
        assert_eq!(ask("mcp__db__query", json!({"sql":"select 1"})), Some(("Use mcp__db__query".into(), r#"{"sql":"select 1"}"#.into())));
    }

    #[test]
    fn answers_become_hook_output() {
        let yes: Value = serde_json::from_str(&Answer { key: "k".into(), allow: true }.hook_output()).unwrap();
        assert_eq!(yes["hookSpecificOutput"]["hookEventName"], "PermissionRequest");
        assert_eq!(yes["hookSpecificOutput"]["decision"]["behavior"], "allow");
        let no: Value = serde_json::from_str(&Answer { key: "k".into(), allow: false }.hook_output()).unwrap();
        assert_eq!(no["hookSpecificOutput"]["decision"]["behavior"], "deny");
        assert!(no["hookSpecificOutput"]["decision"]["message"].is_string());
    }

    // E6: what our OpenCode plugin sends, in Claude's shape, gives the
    // same states (crates/model/opencode/index.js).
    #[test]
    fn an_opencode_turn() {
        let at = |ms: u64, v: Value| Event::Hook(HookEvent::parse(&v, ms).expect("parses"));
        let mut r = next(&AgentRecord::default(), &at(1, json!({"hook_event_name":"SessionStart"})));
        assert_eq!(r.state, State::Idle);
        r = next(&r, &at(2, json!({"hook_event_name":"UserPromptSubmit","session_id":"ses_1","prompt":"Fix the login\nand tests"})));
        assert_eq!((r.state, r.task.as_deref()), (State::Working, Some("Fix the login")));
        // session.execution.started right after: no prompt, the task stays.
        r = next(&r, &at(3, json!({"hook_event_name":"UserPromptSubmit","session_id":"ses_1","prompt":""})));
        assert_eq!(r.task.as_deref(), Some("Fix the login"));
        // permission.asked for the shell.
        r = next(&r, &at(4, json!({"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"npm test"}})));
        assert_eq!((r.state, r.waiting.as_deref()), (State::NeedsYou, Some("Bash: npm test")));
        assert_eq!(r.ask.as_ref().map(|a| a.verb.as_str()), Some("Run"));
        // permission.replied: back to work, the question is gone.
        r = next(&r, &at(5, json!({"hook_event_name":"PostToolUse"})));
        assert_eq!((r.state, r.ask.is_none()), (State::Working, true));
        // An older event that arrives late changes nothing.
        assert_eq!(next(&r, &at(4, json!({"hook_event_name":"Stop"}))).state, State::Working);
        // session.execution.succeeded.
        r = next(&r, &at(6, json!({"hook_event_name":"Stop"})));
        assert_eq!(r.state, State::Done);
        // question.asked, then session.execution.failed.
        r = next(&r, &at(7, json!({"hook_event_name":"Notification","notification_type":"elicitation_dialog","message":"Which database?"})));
        assert_eq!((r.state, r.waiting.as_deref()), (State::NeedsYou, Some("Which database?")));
        r = next(&r, &at(8, json!({"hook_event_name":"StopFailure","error":"Rate limited"})));
        assert_eq!(r.waiting.as_deref(), Some("Rate limited"));
        // session.execution.interrupted while working.
        r = next(&r, &at(9, json!({"hook_event_name":"UserPromptSubmit","prompt":"again"})));
        r = next(&r, &at(10, json!({"hook_event_name":"Notification","notification_type":"idle_prompt"})));
        assert_eq!(r.state, State::Idle);
    }
}
