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
    /// When the last hook event was applied, in ms since the epoch.
    #[serde(default)]
    pub updated_ms: u64,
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
    /// `PostToolUse` or `PostToolUseFailure`.
    ToolDone,
    PermissionRequest { tool: String, detail: Option<String> },
    /// `permission_prompt`, `agent_needs_input` or `elicitation_dialog`.
    NeedsInput { message: Option<String> },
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

impl HookEvent {
    /// Reads the JSON Claude Code passes on stdin. `None` for events the
    /// rules don't use, so the caller can skip writing anything.
    pub fn parse(v: &Value, ms: u64) -> Option<Self> {
        let s = |k: &str| v.get(k).and_then(Value::as_str);
        let kind = match s("hook_event_name")? {
            "SessionStart" => HookKind::SessionStart,
            "UserPromptSubmit" => HookKind::UserPromptSubmit { prompt: first_line(s("prompt").unwrap_or("")) },
            "PostToolUse" | "PostToolUseFailure" => HookKind::ToolDone,
            "PermissionRequest" => {
                let input = v.get("tool_input");
                let detail = ["command", "file_path", "url", "pattern"]
                    .iter()
                    .find_map(|k| input?.get(*k)?.as_str())
                    .map(first_line);
                HookKind::PermissionRequest { tool: s("tool_name").unwrap_or("a tool").to_string(), detail }
            }
            "Notification" => match s("notification_type")? {
                "permission_prompt" | "agent_needs_input" | "elicitation_dialog" => {
                    HookKind::NeedsInput { message: s("message").map(first_line) }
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
            // questions concern you.
            if h.subagent && !matches!(h.kind, HookKind::PermissionRequest { .. }) {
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
                HookKind::ToolDone => {
                    if rec.state == State::NeedsYou {
                        out.state = State::Working;
                        out.waiting = None;
                    }
                }
                HookKind::PermissionRequest { tool, detail } => {
                    out.state = State::NeedsYou;
                    out.waiting = Some(match detail {
                        Some(d) => clip(&format!("{tool}: {d}")),
                        None => tool.clone(),
                    });
                }
                HookKind::NeedsInput { message } => {
                    out.state = State::NeedsYou;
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
}
