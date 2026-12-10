//! `codes-hq try <folder>`: start an agent and print its states (M1's check).

use crate::{agents, watcher};
use codes_hq_backend::{BackendEvent, HcBackend, SessionBackend, TerminalId};
use codes_hq_model::{AgentRecord, AgentSlot, Config, Event, Office, Paths, State, next, paths::new_agent_id};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Instant;

/// Everything the trial listens to, on one channel.
enum Msg {
    State(String, AgentRecord),
    Backend(BackendEvent),
}

/// M1's "Done when": start Claude at a desk and print its states while you
/// use it with `hc attach`.
pub fn run(args: &[String]) -> Result<(), String> {
    let mut folder = None;
    let mut account_name = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--account" => account_name = Some(it.next().ok_or("--account needs a name")?.clone()),
            _ => folder = Some(PathBuf::from(a)),
        }
    }
    let folder = folder.ok_or("which folder? codes-hq try <folder>")?;
    let folder = folder.canonicalize().map_err(|e| format!("{}: {e}", folder.display()))?;
    if !folder.is_dir() {
        return Err(format!("{} is not a folder", folder.display()));
    }

    let paths = Paths::from_env();
    let config = Config::load_or_create(&paths.config_file())?;
    agents::write_hooks_file(&paths)?;

    let mut office = Office::load(&paths.office_file()).map_err(|e| e.to_string())?;
    let desk = office.add_desk(folder.clone());
    let account_name = account_name
        .or_else(|| office.desks[desk].last_account.clone())
        .unwrap_or_else(|| "claude".to_string());
    let account = config
        .accounts
        .get(&account_name)
        .ok_or_else(|| format!("no account {account_name:?} in {}", paths.config_file().display()))?;
    let id = new_agent_id(&office.agent_ids());

    let backend = HcBackend::connect(&agents::session(), agents::app_labels()).map_err(|e| e.to_string())?;
    let events = backend.events();
    let (watcher, states) = watcher::StateWatcher::start(paths.clone()).map_err(|e| e.to_string())?;

    let terminal = backend
        .start(agents::start_spec(account, &folder, &id, &paths))
        .map_err(|e| format!("could not start {}: {e}", account.command.join(" ")))?;

    // The desk remembers its agent and account, as the app will.
    office.desks[desk].last_account = Some(account_name.clone());
    office.desks[desk].agents.push(AgentSlot { id: id.clone(), account: account_name.clone(), avatar: None, worktree: None });
    office.save(&paths.office_file()).map_err(|e| e.to_string())?;

    println!("Agent {id} ({account_name}) is at the {} desk, in terminal {terminal}.", office.desks[desk].name());
    println!("Use it from another terminal:\n");
    println!("    HC_SESSION={} hc attach {terminal}      (Ctrl+\\ detaches)\n", agents::session());
    println!("States follow. Ctrl+C stops watching; the agent keeps running.\n");

    // Merge both sources into one channel. Threads + channels let us wait
    // on two receivers at once without async.
    let (tx, rx) = mpsc::channel();
    {
        let tx = tx.clone();
        std::thread::spawn(move || {
            for (agent, rec) in states {
                if tx.send(Msg::State(agent, rec)).is_err() {
                    break;
                }
            }
        });
    }
    std::thread::spawn(move || {
        for ev in events {
            if tx.send(Msg::Backend(ev)).is_err() {
                break;
            }
        }
    });

    let start = Instant::now();
    let mut shown = AgentRecord::default();
    let print = |rec: &AgentRecord, extra: &str| {
        let detail = match rec.state {
            State::Working => rec.task.as_deref().map(|t| format!("  “{t}”")),
            State::NeedsYou => rec.waiting.as_deref().map(|w| format!("  {w}")),
            _ => None,
        };
        println!("{:>7.1}s  {}{}{extra}", start.elapsed().as_secs_f32(), rec.state.label(), detail.unwrap_or_default());
    };
    print(&shown, "  (starting)");

    for msg in rx {
        match msg {
            Msg::State(agent, rec) if agent == id => {
                if (rec.state, &rec.task, &rec.waiting) != (shown.state, &shown.task, &shown.waiting) {
                    print(&rec, "");
                }
                shown = rec;
            }
            Msg::Backend(BackendEvent::Finished { id: t, exit_code, reason }) if t == terminal => {
                shown = next(&shown, &Event::Finished);
                let code = exit_code.map(|c| format!(" {c}")).unwrap_or_default();
                print(&shown, &format!("  ({reason}{code})"));
                forget(&backend, &terminal, &paths, &id);
                break;
            }
            Msg::Backend(BackendEvent::Disconnected) => println!("          (lost herdr-core; reconnecting…)"),
            Msg::Backend(BackendEvent::Resync { terminals }) => {
                if !terminals.iter().any(|t| t.id == terminal && t.live) {
                    shown = next(&shown, &Event::Finished);
                    print(&shown, "  (gone after reconnect)");
                    forget(&backend, &terminal, &paths, &id);
                    break;
                }
                println!("          (reconnected)");
            }
            _ => {}
        }
    }
    drop(watcher);
    Ok(())
}

/// The program ended: free the terminal and the seat. The desk stays.
fn forget(backend: &HcBackend, terminal: &TerminalId, paths: &Paths, id: &str) {
    let _ = backend.end(terminal);
    if let Ok(mut office) = Office::load(&paths.office_file())
        && let Some((d, s)) = office.find_agent(id)
    {
        office.desks[d].agents.remove(s);
        let _ = office.save(&paths.office_file());
    }
}
