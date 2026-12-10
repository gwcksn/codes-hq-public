//! Writing files so a reader never sees half of one, and the agent files.

use crate::{AgentRecord, Paths, paths::valid_agent_id};
use std::io::Write;
use std::path::Path;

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

/// An agent id from a file name such as `a7f3c2.json`.
pub fn agent_id_of(path: &Path) -> Option<String> {
    if path.extension()? != "json" {
        return None;
    }
    let stem = path.file_stem()?.to_str()?;
    valid_agent_id(stem).then(|| stem.to_string())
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
    fn ids_from_file_names() {
        assert_eq!(agent_id_of(Path::new("/a/abc123.json")).as_deref(), Some("abc123"));
        assert_eq!(agent_id_of(Path::new("/a/.abc123.json.5.tmp")), None);
        assert_eq!(agent_id_of(Path::new("/a/abc123.lock")), None);
    }
}
