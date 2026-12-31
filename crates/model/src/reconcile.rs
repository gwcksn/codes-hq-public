//! Matching what herdr-core runs to the desks, at start and after a
//! reconnect (ARCHITECTURE "What is saved").

use crate::office::{AgentSlot, MAX_AGENTS_PER_DESK, MAX_TERMINALS_PER_DESK, Office, TermSlot};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// One terminal as herdr-core lists it.
pub struct Found<'a> {
    pub labels: &'a BTreeMap<String, String>,
    pub cwd: &'a Path,
    pub live: bool,
}

impl Office {
    /// Drops the agents and terminals that are gone, and gives the ones
    /// without a seat their desk back from their folder.
    pub fn reconcile(&mut self, list: &[Found]) {
        let live: HashMap<&str, &Found> = list
            .iter()
            .filter(|t| t.live)
            // Only agents this app started carry an account; test shells
            // in the same session (M0, `try`) are left alone.
            .filter(|t| t.labels.contains_key("account"))
            .filter_map(|t| Some((t.labels.get("agent")?.as_str(), t)))
            .collect();
        // Seats whose program ended while we were away.
        for desk in &mut self.desks {
            desk.agents.retain(|a| live.contains_key(a.id.as_str()));
        }
        for (id, t) in &live {
            if self.find_agent(id).is_none() {
                // An agent in its own copy belongs to the desk that holds it.
                let own = t.labels.get("worktree").and_then(|_| self.desk_for(t.cwd));
                let d = own.unwrap_or_else(|| self.add_desk(t.cwd.to_path_buf()));
                let account = t.labels.get("account").cloned().unwrap_or_default();
                if self.desks[d].agents.len() < MAX_AGENTS_PER_DESK {
                    self.desks[d].agents.push(AgentSlot { id: id.to_string(), account, avatar: None, worktree: t.labels.get("worktree").cloned() });
                }
            }
        }
        // Terminals (D19): finished ones stay too, so you can read how it ended.
        let shells: HashMap<&str, &Found> = list.iter().filter_map(|t| Some((t.labels.get("terminal")?.as_str(), t))).collect();
        for desk in &mut self.desks {
            desk.terminals.retain(|t| shells.contains_key(t.id.as_str()));
        }
        for (id, t) in &shells {
            if self.find_terminal(id).is_none() {
                let d = match self.desk_for(t.cwd) {
                    Some(d) => d,
                    None => self.add_desk(t.cwd.to_path_buf()),
                };
                if self.desks[d].terminals.len() < MAX_TERMINALS_PER_DESK {
                    self.desks[d].terminals.push(TermSlot {
                        id: id.to_string(),
                        command: t.labels.get("command").cloned(),
                        worktree: t.labels.get("worktree").cloned(),
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn an_agent_in_its_own_copy_comes_back_to_its_desk() {
        let mut o = Office::default();
        let d = o.add_desk("/p/a".into());
        let l = labels(&[("agent", "x1"), ("account", "oc"), ("worktree", "a-x1")]);
        o.reconcile(&[Found { labels: &l, cwd: Path::new("/p/a/.claude/worktrees/a-x1"), live: true }]);
        assert_eq!((o.desks.len(), o.desks[d].agents.len()), (1, 1));
    }

    #[test]
    fn keeps_what_runs_and_drops_what_is_gone() {
        let mut o = Office::default();
        let d = o.add_desk("/p/a".into());
        for id in ["kept", "gone"] {
            o.desks[d].agents.push(AgentSlot { id: id.into(), account: "claude".into(), avatar: None, worktree: None });
        }
        o.desks[d].terminals.push(TermSlot { id: "closed".into(), command: None, worktree: None });

        let kept = labels(&[("agent", "kept"), ("account", "claude")]);
        let new = labels(&[("agent", "new"), ("account", "cwork"), ("worktree", "w")]);
        let trial = labels(&[("agent", "trial")]);
        let done = labels(&[("terminal", "t1"), ("command", "npm test")]);
        o.reconcile(&[
            Found { labels: &kept, cwd: Path::new("/p/a"), live: true },
            Found { labels: &new, cwd: Path::new("/p/b"), live: true },
            Found { labels: &trial, cwd: Path::new("/p/c"), live: true },
            Found { labels: &done, cwd: Path::new("/p/a"), live: false },
        ]);

        let a = o.desk_index(Path::new("/p/a")).unwrap();
        assert_eq!(o.desks[a].agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["kept"]);
        assert_eq!(o.desks[a].terminals.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["t1"]);
        let b = o.desk_index(Path::new("/p/b")).unwrap();
        assert_eq!(o.desks[b].agents[0].worktree.as_deref(), Some("w"));
        assert_eq!(o.desk_index(Path::new("/p/c")), None);
    }
}
