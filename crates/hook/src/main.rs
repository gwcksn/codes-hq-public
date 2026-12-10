//! `codes-hq-hook`: Claude Code runs it with the event JSON on stdin.
//!
//! It must finish in a few milliseconds, print nothing and always exit 0:
//! a broken hook must never disturb Claude. So every failure just stops.

use codes_hq_model::{Event, HookEvent, Paths, files, next, paths::valid_agent_id};
use std::io::Read;
use std::time::{SystemTime, UNIX_EPOCH};

/// Claude's hook input is small; anything bigger is not for us.
const MAX_INPUT: u64 = 1 << 20;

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
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
    let event = HookEvent::parse(&value, ms)?;

    let paths = Paths::from_env();
    let dir = paths.agents_dir();
    std::fs::create_dir_all(&dir).ok()?;
    // Hooks of one agent can run at the same time (parallel tools). The lock
    // makes read → next → write one step, so no update is lost.
    let lock = std::fs::File::create(dir.join(format!("{id}.lock"))).ok()?;
    lock.lock().ok()?;
    let before = files::read_agent(&paths, &id).unwrap_or_default();
    let after = next(&before, &Event::Hook(event));
    if after != before {
        files::write_agent(&paths, &id, &after).ok()?;
    }
    Some(())
}
