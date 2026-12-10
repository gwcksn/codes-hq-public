//! The folders inside a place, for Add projects (SPEC §4).

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub name: String,
    pub path: PathBuf,
    /// Already in the office: shown ticked and disabled.
    pub has_desk: bool,
}

/// The visible folders directly inside `place`, sorted by name without
/// regard to case. Symlinks to folders count as folders.
pub fn list_folders(place: &Path, desks: &[PathBuf]) -> std::io::Result<Vec<Folder>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(place)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if !std::fs::metadata(&path).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let has_desk = desks.contains(&path);
        out.push(Folder { name, path, has_desk });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::temp_dir;

    #[test]
    fn lists_visible_folders_by_name() {
        let place = temp_dir("projects-list");
        for d in ["blog", "Configs", "atlas", ".hidden"] {
            std::fs::create_dir_all(place.join(d)).unwrap();
        }
        std::fs::write(place.join("notes.txt"), "x").unwrap();
        let got = list_folders(&place, &[place.join("blog")]).unwrap();
        let names: Vec<_> = got.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["atlas", "blog", "Configs"]);
        assert!(got[1].has_desk && !got[0].has_desk);
    }

    #[test]
    fn a_missing_place_is_an_error() {
        assert!(list_folders(Path::new("/nonexistent/codes-hq"), &[]).is_err());
    }
}
