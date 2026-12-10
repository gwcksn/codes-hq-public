//! Watches `agents/*.json` (written by `codes-hq-hook`) and reports changes.
//! It also reads every file at start, so states are right after the app
//! was closed.

use codes_hq_model::{AgentRecord, Paths, files};
use notify::{EventKind, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

/// Keep this alive: dropping it stops the watching.
pub struct StateWatcher {
    _watcher: notify::RecommendedWatcher,
}

impl StateWatcher {
    /// Reports `(agent id, record)` for every agent file now, then for every
    /// change. A record is only sent when it differs from the last one sent.
    pub fn start(paths: Paths) -> notify::Result<(Self, Receiver<(String, AgentRecord)>)> {
        let dir = paths.agents_dir();
        std::fs::create_dir_all(&dir)?;
        let (path_tx, path_rx) = mpsc::channel::<PathBuf>();
        let (out_tx, out_rx) = mpsc::channel();

        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let Ok(ev) = res else { return };
            // The hook writes a temporary file and renames it: the rename
            // (or a create) is what matters, not the temporary's writes.
            if matches!(ev.kind, EventKind::Create(_) | EventKind::Modify(_)) {
                for p in ev.paths {
                    let _ = path_tx.send(p);
                }
            }
        })?;
        watcher.watch(&dir, RecursiveMode::NonRecursive)?;

        std::thread::Builder::new().name("state-watcher".into()).spawn(move || {
            let mut last: HashMap<String, AgentRecord> = HashMap::new();
            let mut report = |id: String| {
                let Some(rec) = files::read_agent(&paths, &id) else { return true };
                if last.get(&id) == Some(&rec) {
                    return true;
                }
                last.insert(id.clone(), rec.clone());
                out_tx.send((id, rec)).is_ok()
            };
            // Everything that's there already.
            if let Ok(entries) = std::fs::read_dir(paths.agents_dir()) {
                for e in entries.flatten() {
                    if let Some(id) = files::agent_id_of(&e.path())
                        && !report(id)
                    {
                        return;
                    }
                }
            }
            for p in path_rx {
                if let Some(id) = files::agent_id_of(&p)
                    && !report(id)
                {
                    return;
                }
            }
        })?;
        Ok((Self { _watcher: watcher }, out_rx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codes_hq_model::State;
    use std::time::Duration;

    #[test]
    fn reports_existing_and_new_states() {
        let root = std::env::temp_dir().join(format!("codes-hq-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::under(&root);
        let rec = |state| AgentRecord { state, ..Default::default() };
        files::write_agent(&paths, "aaa111", &rec(State::Idle)).unwrap();

        let (_w, rx) = StateWatcher::start(paths.clone()).unwrap();
        let wait = || rx.recv_timeout(Duration::from_secs(5)).expect("a report");
        assert_eq!(wait(), ("aaa111".to_string(), rec(State::Idle)));

        files::write_agent(&paths, "aaa111", &rec(State::Working)).unwrap();
        assert_eq!(wait(), ("aaa111".to_string(), rec(State::Working)));
        files::write_agent(&paths, "bbb222", &rec(State::Done)).unwrap();
        assert_eq!(wait(), ("bbb222".to_string(), rec(State::Done)));
        // Writing the same record again reports nothing.
        files::write_agent(&paths, "bbb222", &rec(State::Done)).unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
