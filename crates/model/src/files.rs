//! Writing files so a reader never sees half of one, and the agent files.

use crate::{AgentRecord, Answer, Paths, paths::valid_agent_id};
use std::io::Write;
use std::path::Path;
use std::time::Duration;

/// Writes to a temporary file next to `path`, then renames it over `path`.
/// A rename within one folder is atomic, so readers see the old or the new
/// file, never a mix.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// The agent's last record, or `None` if it has none or it can't be read.
pub fn read_agent(paths: &Paths, id: &str) -> Option<AgentRecord> {
    if !valid_agent_id(id) {
        return None;
    }
    let bytes = std::fs::read(paths.agent_file(id)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn write_agent(paths: &Paths, id: &str, rec: &AgentRecord) -> std::io::Result<()> {
    if !valid_agent_id(id) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad agent id"));
    }
    let bytes = serde_json::to_vec_pretty(rec).map_err(std::io::Error::other)?;
    write_atomic(&paths.agent_file(id), &bytes)
}

/// The office's answer for an agent (E3), if there is one.
pub fn read_answer(paths: &Paths, id: &str) -> Option<Answer> {
    if !valid_agent_id(id) {
        return None;
    }
    serde_json::from_slice(&std::fs::read(paths.answer_file(id)).ok()?).ok()
}

/// Leaves an answer for the agent's waiting `PermissionRequest` hook (E3).
pub fn write_answer(paths: &Paths, id: &str, answer: &Answer) -> std::io::Result<()> {
    if !valid_agent_id(id) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad agent id"));
    }
    std::fs::create_dir_all(paths.answers_dir())?;
    let bytes = serde_json::to_vec(answer).map_err(std::io::Error::other)?;
    write_atomic(&paths.answer_file(id), &bytes)
}

pub fn remove_answer(paths: &Paths, id: &str) {
    if valid_agent_id(id) {
        let _ = std::fs::remove_file(paths.answer_file(id));
    }
}

/// An agent id from a file name such as `a7f3c2.json`.
pub fn agent_id_of(path: &Path) -> Option<String> {
    if path.extension()? != "json" {
        return None;
    }
    let stem = path.file_stem()?.to_str()?;
    valid_agent_id(stem).then(|| stem.to_string())
}

/// Removes the state, lock and answer files of agents not in `keep`. Files
/// newer than `grace` stay: they may belong to an agent just started.
pub fn sweep(paths: &Paths, keep: &[String], grace: Duration) {
    for dir in [paths.agents_dir(), paths.answers_dir()] {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        for e in entries.flatten() {
            let path = e.path();
            let ours = path.extension().is_some_and(|x| x == "json" || x == "lock");
            let id = path.file_stem().and_then(|s| s.to_str()).filter(|s| ours && valid_agent_id(s));
            let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|a| a >= grace));
            if old && id.is_some_and(|id| !keep.iter().any(|k| k == id)) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn temp_dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("codes-hq-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::State;

    #[test]
    fn agent_record_round_trip() {
        let paths = Paths::under(&temp_dir("agents"));
        assert_eq!(read_agent(&paths, "abc123"), None);
        let rec = AgentRecord { state: State::Done, updated_ms: 7, ..Default::default() };
        write_agent(&paths, "abc123", &rec).unwrap();
        assert_eq!(read_agent(&paths, "abc123"), Some(rec));
        // No temporary files are left behind.
        let names: Vec<_> = std::fs::read_dir(paths.agents_dir()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["abc123.json"]);
    }

    #[test]
    fn bad_ids_are_refused() {
        let paths = Paths::under(&temp_dir("badid"));
        assert!(write_agent(&paths, "../evil", &AgentRecord::default()).is_err());
        assert_eq!(read_agent(&paths, "../evil"), None);
    }

    #[test]
    fn sweep_removes_only_agents_that_are_gone() {
        let paths = Paths::under(&temp_dir("sweep"));
        for id in ["kept", "gone"] {
            write_agent(&paths, id, &AgentRecord::default()).unwrap();
            write_answer(&paths, id, &Answer { key: String::new(), allow: true }).unwrap();
        }
        std::fs::write(paths.agents_dir().join("gone.lock"), "").unwrap();
        let keep = ["kept".to_string()];
        sweep(&paths, &keep, Duration::from_secs(60));
        assert!(read_agent(&paths, "gone").is_some(), "too new to remove");
        sweep(&paths, &keep, Duration::ZERO);
        assert!(read_agent(&paths, "kept").is_some() && read_answer(&paths, "kept").is_some());
        assert!(read_agent(&paths, "gone").is_none() && read_answer(&paths, "gone").is_none());
        assert!(!paths.agents_dir().join("gone.lock").exists());
    }

    #[test]
    fn ids_from_file_names() {
        assert_eq!(agent_id_of(Path::new("/a/abc123.json")).as_deref(), Some("abc123"));
        assert_eq!(agent_id_of(Path::new("/a/.abc123.json.5.tmp")), None);
        assert_eq!(agent_id_of(Path::new("/a/abc123.lock")), None);
    }

    #[test]
    fn answers_are_written_read_and_removed() {
        let paths = Paths::under(&temp_dir("answers"));
        assert_eq!(read_answer(&paths, "a1"), None);
        let a = Answer { key: "5-9".into(), allow: true };
        write_answer(&paths, "a1", &a).unwrap();
        assert_eq!(read_answer(&paths, "a1"), Some(a));
        remove_answer(&paths, "a1");
        assert_eq!(read_answer(&paths, "a1"), None);
        assert!(write_answer(&paths, "../x", &Answer { key: String::new(), allow: true }).is_err());
    }
}
