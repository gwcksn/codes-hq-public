//! Starting agents: the hooks file and the herdr-core start spec.

use codes_hq_backend::{Size, StartSpec};
use codes_hq_model::{Account, Paths, files, hooks, paths::STATE_DIR_VAR};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const SESSION: &str = "codes-hq";

/// The herdr-core session: `codes-hq`, or `CODES_HQ_SESSION` for a dev copy
/// (`just dev`), which then can't see or end the main app's agents.
pub fn session() -> String {
    std::env::var("CODES_HQ_SESSION").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| SESSION.into())
}

/// A dev copy runs in its own session, under its own window name.
pub fn is_dev() -> bool {
    session() != SESSION
}
pub const DEFAULT_SIZE: Size = Size { cols: 100, rows: 40 };

/// The labels every terminal of ours carries.
pub fn app_labels() -> BTreeMap<String, String> {
    [("app".to_string(), "codes-hq".to_string())].into()
}

/// `codes-hq-hook` sits next to this program (cargo builds both into the
/// same folder; `just build` makes sure of it).
pub fn hook_binary() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let hook = exe.with_file_name("codes-hq-hook");
    if hook.is_file() {
        Ok(hook)
    } else {
        Err(format!(
            "{} is missing. Build it with `cargo build -p codes-hq-hook` (or `just build`).",
            hook.display()
        ))
    }
}

/// Writes `hooks.json` for this build's hook. Done at every start, so it
/// always points at the right binary.
pub fn write_hooks_file(paths: &Paths) -> Result<PathBuf, String> {
    let hook = hook_binary()?;
    let file = paths.hooks_file();
    files::write_atomic(&file, hooks::hooks_json(&hook).as_bytes()).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(file)
}

/// How herdr-core should start agent `id` at `folder` with `account`.
pub fn start_spec(account: &Account, folder: &Path, id: &str, paths: &Paths) -> StartSpec {
    let mut argv = account.command.clone();
    argv.extend(hooks::settings_args(&paths.hooks_file()));
    let mut env = account.env.clone();
    env.insert("CODES_HQ_AGENT".into(), id.into());
    // The hook runs in the login environment, so tell it where we look.
    env.insert(STATE_DIR_VAR.into(), paths.state_dir.to_string_lossy().into_owned());
    let mut labels = app_labels();
    labels.insert("agent".into(), id.into());
    StartSpec { cwd: folder.to_path_buf(), argv, env, labels, size: DEFAULT_SIZE }
}

/// How herdr-core should start terminal `id` (D19): your shell from
/// `$SHELL`, or `command` run by it, so its exit code is the command's.
/// No `account` label, so it's never taken for an agent.
pub fn terminal_spec(folder: &Path, id: &str, command: Option<&str>, worktree: Option<&str>) -> StartSpec {
    let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/bash".into());
    let argv = match command {
        // A login shell, so PATH has what your terminal has (nvm, flutter, …).
        Some(c) => vec![shell, "-lc".into(), c.into()],
        None => vec![shell],
    };
    let mut labels = app_labels();
    labels.insert("terminal".into(), id.into());
    if let Some(c) = command {
        labels.insert("command".into(), c.into());
    }
    if let Some(w) = worktree {
        labels.insert("worktree".into(), w.into());
    }
    let env = [("CODES_HQ_TERMINAL".to_string(), id.to_string())].into();
    StartSpec { cwd: folder.to_path_buf(), argv, env, labels, size: DEFAULT_SIZE }
}

/// The folder an agent's own copy lives in (`claude --worktree`).
pub fn worktree_dir(desk: &Path, name: &str) -> PathBuf {
    desk.join(".claude").join("worktrees").join(name)
}

/// `--worktree <name>`: Claude Code makes the worktree and its branch
/// itself (ARCHITECTURE "A second agent in its own copy"). The label lets
/// a restart know it works in its own copy.
pub fn add_worktree(spec: &mut StartSpec, name: &str) {
    spec.argv.push("--worktree".into());
    spec.argv.push(name.into());
    spec.labels.insert("worktree".into(), name.into());
}

/// A short, git-safe worktree name, unique by agent id: `bakery-a7f3c2`.
pub fn worktree_name(desk: &str, id: &str) -> String {
    let base: String = desk
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .take(24)
        .collect();
    let base = base.trim_matches('-');
    if base.is_empty() { format!("agent-{id}") } else { format!("{base}-{id}") }
}

/// `git -C <folder> rev-parse` succeeds. Runs git; call it off the UI thread.
pub fn is_git_repo(folder: &Path) -> bool {
    std::process::Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(["rev-parse", "--is-inside-work-tree"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_runs_the_command_through_the_shell() {
        let t = terminal_spec(Path::new("/p/orbit"), "t1", Some("flutter run"), Some("orbit-1"));
        assert_eq!(&t.argv[1..], ["-lc", "flutter run"]);
        assert_eq!(t.labels["terminal"], "t1");
        assert_eq!(t.labels["command"], "flutter run");
        assert_eq!(t.labels["worktree"], "orbit-1");
        assert!(!t.labels.contains_key("account"));
        assert_eq!(terminal_spec(Path::new("/p"), "t2", None, None).argv.len(), 1);
        assert_eq!(worktree_dir(Path::new("/p/orbit"), "orbit-1"), Path::new("/p/orbit/.claude/worktrees/orbit-1"));
    }

    #[test]
    fn worktree_names_are_safe() {
        assert_eq!(worktree_name("bakery", "a7f3c2"), "bakery-a7f3c2");
        assert_eq!(worktree_name("my app (old)", "a7f3c2"), "my-app--old-a7f3c2");
        assert_eq!(worktree_name("ąę", "a7f3c2"), "agent-a7f3c2");
    }

    #[test]
    fn worktree_args_go_after_the_command() {
        let account = Account { label: "P".into(), command: vec!["claude".into()], env: Default::default(), outfit: None };
        let paths = Paths::under(Path::new("/h"));
        let mut s = start_spec(&account, Path::new("/p/bakery"), "a7f3c2", &paths);
        add_worktree(&mut s, "bakery-a7f3c2");
        assert_eq!(s.argv[s.argv.len() - 2..], ["--worktree", "bakery-a7f3c2"]);
        assert_eq!(s.labels["worktree"], "bakery-a7f3c2");
    }

    #[test]
    fn this_repo_is_git() {
        assert!(is_git_repo(Path::new(env!("CARGO_MANIFEST_DIR"))));
        assert!(!is_git_repo(Path::new("/")));
    }

    #[test]
    fn spec_adds_hooks_agent_and_labels() {
        let account = Account {
            label: "Work".into(),
            command: vec!["cwork".into()],
            env: [("X".to_string(), "1".to_string())].into(),
            outfit: None,
        };
        let paths = Paths::under(Path::new("/h"));
        let s = start_spec(&account, Path::new("/p/bakery"), "a7f3c2", &paths);
        assert_eq!(s.argv, ["cwork", "--settings", "/h/state/hooks.json"]);
        assert_eq!(s.env["CODES_HQ_AGENT"], "a7f3c2");
        assert_eq!(s.env["CODES_HQ_STATE_DIR"], "/h/state");
        assert_eq!(s.env["X"], "1");
        assert_eq!(s.labels["app"], "codes-hq");
        assert_eq!(s.labels["agent"], "a7f3c2");
        assert_eq!(s.cwd, Path::new("/p/bakery"));
    }
}
