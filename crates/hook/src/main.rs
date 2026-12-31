//! `codes-hq-hook`: Claude Code runs it with the event JSON on stdin, and
//! so does our OpenCode plugin, in the same shape (E6).
//!
//! It must finish in a few milliseconds, print nothing and always exit 0:
//! a broken hook must never disturb Claude. So every failure just stops.
//!
//! One exception (E3, D37): for a yes/no permission question it then waits
//! for the office's answer and prints it. It gives up, printing nothing, as
//! soon as the question is gone (answered in the terminal, a newer one, the
//! agent ended) or after [`WAIT`]. Claude's own prompt works all along.

use codes_hq_model::{Event, HookEvent, HookKind, Paths, State, files, next, paths::valid_agent_id};
use std::io::{Read, Write};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Claude's hook input is small; anything bigger is not for us.
const MAX_INPUT: u64 = 1 << 20;

/// How long a question waits for the office. Under the `timeout` of the
/// `PermissionRequest` hook in `hooks.template.json` (600 s).
const WAIT: Duration = Duration::from_secs(590);

/// How often the waiting hook looks for an answer.
const POLL: Duration = Duration::from_millis(150);

fn main() {
    // A panic would print to stderr, which Claude may show. Stay silent.
    std::panic::set_hook(Box::new(|_| {}));
    let _ = std::panic::catch_unwind(run);
    std::process::exit(0);
}

fn run() -> Option<()> {
    // Started by something else than Codes HQ: nothing to do.
    let id = std::env::var("CODES_HQ_AGENT").ok()?;
    if !valid_agent_id(&id) {
        return None;
    }
    let mut input = Vec::new();
    std::io::stdin().take(MAX_INPUT).read_to_end(&mut input).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&input).ok()?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
    // Our OpenCode plugin stamps the time it saw the event, so events it
    // sends at once still apply in order (E6). Claude never sets it.
    let ms = value.get("codes_hq_ms").and_then(serde_json::Value::as_u64).unwrap_or(now);
    let mut event = HookEvent::parse(&value, ms)?;
    // A question the office may answer gets its own key (E3).
    let key = match &mut event.kind {
        HookKind::PermissionRequest { ask: Some(ask), .. } => {
            ask.key = format!("{ms}-{}", std::process::id());
            Some(ask.key.clone())
        }
        _ => None,
    };

    let paths = Paths::from_env();
    let dir = paths.agents_dir();
    std::fs::create_dir_all(&dir).ok()?;
    {
        let _lock = lock(&paths, &id)?;
        let before = files::read_agent(&paths, &id).unwrap_or_default();
        let after = next(&before, &Event::Hook(event));
        if after != before {
            files::write_agent(&paths, &id, &after).ok()?;
        }
        // The lock is let go here, before any waiting.
    }
    wait_for_answer(&paths, &id, &key?)
}

/// Waits for the office's answer to question `key` and prints it for
/// Claude. Prints nothing if the question goes away first.
fn wait_for_answer(paths: &Paths, id: &str, key: &str) -> Option<()> {
    let until = Instant::now() + WAIT;
    while Instant::now() < until {
        if let Some(answer) = files::read_answer(paths, id).filter(|a| a.key == key) {
            files::remove_answer(paths, id);
            let mut out = std::io::stdout().lock();
            out.write_all(answer.hook_output().as_bytes()).ok()?;
            out.flush().ok()?;
            // Answered. After a "no" no tool event would ever say so.
            return settle(paths, id, key, State::Working);
        }
        // Answered in the terminal, replaced by a newer question, or ended.
        let rec = files::read_agent(paths, id)?;
        if rec.ask.as_ref().map(|a| a.key.as_str()) != Some(key) {
            return None;
        }
        std::thread::sleep(POLL);
    }
    // Nobody reads an answer any more, so the office must stop offering one.
    settle(paths, id, key, State::NeedsYou)
}

/// Takes question `key` out of the record, unless a newer one replaced it.
/// The agent is then working (answered) or still needs you (given up on).
fn settle(paths: &Paths, id: &str, key: &str, state: State) -> Option<()> {
    let lock = lock(paths, id)?;
    let mut rec = files::read_agent(paths, id)?;
    if rec.ask.as_ref().is_some_and(|a| a.key == key) {
        rec.ask = None;
        rec.state = state;
        if state != State::NeedsYou {
            (rec.waiting, rec.asking) = (None, None);
        }
        files::write_agent(paths, id, &rec).ok()?;
    }
    drop(lock);
    None
}

/// Hooks of one agent can run at the same time (parallel tools). The lock
/// makes read → next → write one step, so no update is lost.
fn lock(paths: &Paths, id: &str) -> Option<std::fs::File> {
    let lock = std::fs::File::create(paths.agents_dir().join(format!("{id}.lock"))).ok()?;
    lock.lock().ok()?;
    Some(lock)
}

#[cfg(test)]
mod tests {
    use super::*;
    use codes_hq_model::{AgentRecord, Ask};

    #[test]
    fn a_question_given_up_on_is_withdrawn() {
        let root = std::env::temp_dir().join(format!("codes-hq-hook-{}", std::process::id()));
        let paths = Paths::under(&root);
        let rec = AgentRecord { state: State::NeedsYou, ask: Some(Ask { key: "1-2".into(), ..Default::default() }), ..Default::default() };
        files::write_agent(&paths, "a1", &rec).unwrap();
        settle(&paths, "a1", "other", State::NeedsYou);
        assert!(files::read_agent(&paths, "a1").unwrap().ask.is_some(), "a newer question stays");
        settle(&paths, "a1", "1-2", State::NeedsYou);
        let r = files::read_agent(&paths, "a1").unwrap();
        assert_eq!((r.state, r.ask), (State::NeedsYou, None));
        // Answered from the office: not waiting any more.
        files::write_agent(&paths, "a1", &AgentRecord { state: State::NeedsYou, waiting: Some("Bash: ls".into()), ..rec }).unwrap();
        settle(&paths, "a1", "1-2", State::Working);
        let r = files::read_agent(&paths, "a1").unwrap();
        assert_eq!((r.state, r.ask, r.waiting), (State::Working, None, None));
        let _ = std::fs::remove_dir_all(root);
    }
}
