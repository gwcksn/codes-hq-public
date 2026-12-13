//! Running `git` for the Changes and Files views (E1, E2). Every function
//! here blocks: call it through `cx.background_executor().spawn`, never on
//! the UI thread. What git prints is read by `codes_hq_model::git`.

use codes_hq_model::{Account, Program};
use codes_hq_model::git::{self, Counts, FileDiff, Status};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Paths in the desk folder that are the agents' own copies (`claude
/// --worktree`). They never show in the lists.
pub const WORKTREES: &str = ".claude/worktrees/";

/// Files we don't open in the viewer.
pub const MAX_FILE: u64 = 2 * 1024 * 1024;

/// The most diff sent to Generate message.
const MAX_PROMPT_DIFF: usize = 60 * 1024;

fn git(folder: &Path) -> Command {
    let mut c = Command::new("git");
    // Diffs are read by `model::git`, which expects `a/` and `b/` (some
    // configs use `diff.mnemonicPrefix`), and no colour or pager.
    c.arg("-C").arg(folder);
    // Never wait for a password or a key's passphrase: there is no one to type it.
    c.env("GIT_TERMINAL_PROMPT", "0");
    if std::env::var_os("GIT_SSH_COMMAND").is_none() {
        c.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
    }
    c.stdin(Stdio::null());
    c
}

/// Runs git and returns what it printed. A failure is git's last line of
/// complaint, short enough for the notice bar.
fn run(cmd: &mut Command) -> Result<Vec<u8>, String> {
    let out = cmd.output().map_err(|e| format!("Can't run git: {e}"))?;
    if out.status.success() { Ok(out.stdout) } else { Err(complaint(&out.stderr)) }
}

fn complaint(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let line = text.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("git failed");
    line.trim_start_matches("fatal: ").trim_start_matches("error: ").to_string()
}

/// Makes an agent's own copy for a program that can't (D39): a new branch
/// `name` at the current commit, checked out at `dir`. Never removed by the
/// app, like Claude's.
pub fn add_worktree(folder: &Path, dir: &Path, name: &str) -> Result<(), String> {
    run(git(folder).args(["worktree", "add", "-b", name]).arg(dir)).map(|_| ())
}

/// A folder's changes, as the Changes list shows them.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub status: Status,
    pub staged: Counts,
    pub unstaged: Counts,
    /// Staged files that look like they hold secrets (SPEC §8b).
    pub secrets: Vec<String>,
}

/// The folder's status and the `+a −d` of every file. Doesn't take git's
/// lock, so it never gets in an agent's way.
pub fn snapshot(folder: &Path, hide_worktrees: bool) -> Result<Snapshot, String> {
    let out = run(git(folder).env("GIT_OPTIONAL_LOCKS", "0").args(["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=all"]))?;
    let mut status = git::parse_status(&out);
    if hide_worktrees {
        status = status.without(WORKTREES);
    }
    let numstat = |cached: bool| -> Counts {
        let mut c = git(folder);
        c.env("GIT_OPTIONAL_LOCKS", "0").args(["diff", "--numstat", "-z", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/"]);
        if cached {
            c.arg("--cached");
        }
        run(&mut c).map(|o| git::parse_numstat(&o)).unwrap_or_default()
    };
    let staged = numstat(true);
    let mut unstaged = numstat(false);
    // git counts nothing for a file it doesn't track yet: count its lines.
    for e in status.entries.iter().filter(|e| e.unstaged == Some(git::Kind::Untracked)) {
        unstaged.insert(e.path.clone(), count_lines(&folder.join(&e.path)).map(|n| (n, 0)));
    }
    let secrets = if status.staged().next().is_some() {
        let patch = run(git(folder).env("GIT_OPTIONAL_LOCKS", "0").args(["diff", "--cached", "-U0", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/"])).unwrap_or_default();
        git::split_patch(&String::from_utf8_lossy(&patch)).into_iter().filter(|(p, d)| git::has_secrets(p, d)).map(|(p, _)| p).collect()
    } else {
        vec![]
    };
    Ok(Snapshot { status, staged, unstaged, secrets })
}

/// Lines in a small text file; `None` for a big or binary one.
fn count_lines(path: &Path) -> Option<u32> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_FILE {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.iter().take(8000).any(|b| *b == 0) {
        return None;
    }
    let n = bytes.iter().filter(|b| **b == b'\n').count();
    Some((n + usize::from(!bytes.is_empty() && !bytes.ends_with(b"\n"))) as u32)
}

/// One file's diff: staged, changed, or all new when git doesn't track it.
pub fn file_diff(folder: &Path, path: &str, staged: bool, untracked: bool) -> Result<FileDiff, String> {
    let mut c = git(folder);
    c.env("GIT_OPTIONAL_LOCKS", "0").args(["diff", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/"]);
    let out = if untracked {
        // Exits 1 when the files differ, which they always do here.
        c.args(["--no-index", "--", "/dev/null", path]);
        let out = c.output().map_err(|e| format!("Can't run git: {e}"))?;
        if out.status.code() == Some(1) || out.status.success() { out.stdout } else { return Err(complaint(&out.stderr)) }
    } else {
        if staged {
            c.arg("--cached");
        }
        c.args(["--", path]);
        run(&mut c)?
    };
    Ok(git::parse_diff(&String::from_utf8_lossy(&out)))
}

/// The gutter bars of a file in the Files view: what changed since the
/// last commit, staged or not. Empty for a repository with no commit yet.
pub fn file_marks(folder: &Path, path: &str) -> std::collections::HashMap<u32, git::Mark> {
    let out = run(git(folder).env("GIT_OPTIONAL_LOCKS", "0").args(["diff", "-U0", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/", "HEAD", "--", path]));
    out.map(|o| git::marks(&git::parse_diff(&String::from_utf8_lossy(&o)))).unwrap_or_default()
}

/// `git add` these paths (new, changed or deleted).
pub fn stage(folder: &Path, paths: &[String]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    run(git(folder).args(["add", "-A", "--"]).args(paths)).map(drop)
}

/// Takes these paths out of the next commit; the files keep their changes.
pub fn unstage(folder: &Path, paths: &[String]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    match run(git(folder).args(["restore", "--staged", "--"]).args(paths)) {
        Ok(_) => Ok(()),
        // A repository with no commit yet has nothing to restore from.
        Err(_) => run(git(folder).args(["rm", "--cached", "-r", "-q", "--"]).args(paths)).map(drop),
    }
}

/// Commits what is staged. git's own hooks run as usual.
pub fn commit(folder: &Path, message: &str) -> Result<(), String> {
    let mut child = git(folder)
        .args(["commit", "-q", "-F", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Can't run git: {e}"))?;
    child.stdin.take().expect("piped").write_all(message.as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(complaint(&out.stderr)) }
}

/// Pushes the branch. One with no upstream yet goes to the first remote
/// under the same name, and remembers it.
pub fn push(folder: &Path, has_upstream: bool) -> Result<(), String> {
    if has_upstream {
        return run(git(folder).args(["push", "-q"])).map(drop);
    }
    let remotes = run(git(folder).arg("remote"))?;
    let remotes = String::from_utf8_lossy(&remotes);
    let remote = remotes.lines().find(|r| *r == "origin").or(remotes.lines().next()).ok_or("This repository has no remote to push to")?;
    run(git(folder).args(["push", "-q", "-u", remote, "HEAD"])).map(drop)
}

/// The staged diff, for Generate message. Cut at `MAX_PROMPT_DIFF`.
pub fn staged_patch(folder: &Path) -> Result<(String, bool), String> {
    let out = run(git(folder).args(["diff", "--cached", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/", "--stat", "--patch"]))?;
    let mut text = String::from_utf8_lossy(&out).into_owned();
    let cut = text.len() > MAX_PROMPT_DIFF;
    if cut {
        let mut at = MAX_PROMPT_DIFF;
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        text.truncate(at);
    }
    Ok((text, cut))
}

const PROMPT: &str = "Write a git commit message for the staged changes in the diff on stdin. \
First line: a short summary in the imperative, at most 72 characters. Then a blank line and \
one to three short lines on why, only if it isn't obvious. Plain text: no markdown, no quotes, \
no code fences, nothing before or after the message.";

/// Asks the account to write a commit message from the staged diff. It runs
/// the account's own command (so its own login) through your login shell,
/// with no tools and nothing saved.
pub fn generate_message(folder: &Path, account: &Account) -> Result<String, String> {
    let (patch, cut) = staged_patch(folder)?;
    if patch.trim().is_empty() {
        return Err("Stage some changes first".into());
    }
    let prompt = if cut { format!("{PROMPT} The diff is cut short: it was too long.") } else { PROMPT.to_string() };
    let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/bash".into());
    let mut c = Command::new(shell);
    // "$@" keeps every argument as it is: no quoting to get wrong.
    c.args(["-lc", "exec \"$@\"", "codes-hq-message"]).args(&account.command);
    match account.program {
        Program::Opencode => {
            // Its own model; a private server, and a session kept out of the lists (E6).
            c.args(["run", "--standalone", "--archived", &prompt]);
        }
        _ => {
            c.args(["-p", "--model", "claude-haiku-5-5", "--tools", "", "--no-session-persistence", &prompt]);
        }
    }
    c.envs(&account.env)
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| format!("Can't start {}: {e}", account.command.join(" ")))?;
    let mut stdin = child.stdin.take().expect("piped");
    let writer = std::thread::spawn(move || stdin.write_all(patch.as_bytes()));
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let _ = writer.join();
    if !out.status.success() {
        let why = complaint(&out.stderr);
        return Err(format!("Couldn't write a message: {why}"));
    }
    let msg = clean_message(&String::from_utf8_lossy(&out.stdout));
    if msg.is_empty() { Err("The account wrote no message".into()) } else { Ok(msg) }
}

/// Takes off fences and quotes a model sometimes adds anyway, and what
/// `opencode run` prints around the answer: colour codes and its
/// `> agent · model` line.
fn clean_message(text: &str) -> String {
    let text = strip_ansi(text);
    let lines: Vec<&str> = text
        .trim()
        .lines()
        .filter(|l| !l.trim_start().starts_with("```"))
        .filter(|l| !(l.starts_with("> ") && l.contains(" · ")))
        .collect();
    lines.join("\n").trim().trim_matches('"').trim().to_string()
}

/// Drops terminal escape codes (`ESC [ … letter`).
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.next() == Some('[') {
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The files of a folder for the Files tree: git's list (ignored files left
/// out), or for a folder that isn't a repository, a walk that skips hidden
/// folders and build output. At most `MAX_TREE` files.
pub fn list_files(folder: &Path, is_git: bool, hide_worktrees: bool) -> Vec<String> {
    let mut files: Vec<String> = if is_git {
        run(git(folder).env("GIT_OPTIONAL_LOCKS", "0").args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"]))
            .map(|o| o.split(|b| *b == 0).filter(|f| !f.is_empty()).map(|f| String::from_utf8_lossy(f).into_owned()).collect())
            .unwrap_or_default()
    } else {
        let mut out = vec![];
        walk(folder, folder, &mut out);
        out
    };
    if hide_worktrees {
        files.retain(|f| !f.starts_with(WORKTREES));
    }
    files.sort();
    files.dedup();
    files.truncate(MAX_TREE);
    files
}

pub const MAX_TREE: usize = 20_000;

fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if out.len() >= MAX_TREE {
            return;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            if name.starts_with('.') || name == "target" || name == "node_modules" {
                continue;
            }
            walk(root, &e.path(), out);
        } else if ft.is_file() && let Ok(rel) = e.path().strip_prefix(root) {
            out.push(rel.to_string_lossy().into_owned());
        }
    }
}

/// A file read for the viewer.
pub enum Opened {
    Text(String),
    TooBig,
    Binary,
    Failed(String),
}

pub fn read_file(path: &Path) -> Opened {
    match std::fs::metadata(path) {
        Ok(m) if m.len() > MAX_FILE => return Opened::TooBig,
        Err(e) => return Opened::Failed(e.to_string()),
        _ => {}
    }
    match std::fs::read(path) {
        Ok(b) if b.iter().take(8000).any(|c| *c == 0) => Opened::Binary,
        Ok(b) => Opened::Text(String::from_utf8_lossy(&b).into_owned()),
        Err(e) => Opened::Failed(e.to_string()),
    }
}

/// `folder/path`, for reading a listed file.
pub fn full(folder: &Path, path: &str) -> PathBuf {
    folder.join(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throwaway repository with a bare remote, under the system temp folder.
    fn repo(name: &str) -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("codes-hq-git-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (work, bare) = (base.join("work"), base.join("remote.git"));
        std::fs::create_dir_all(&work).unwrap();
        let sh = |dir: &Path, args: &[&str]| assert!(Command::new("git").arg("-C").arg(dir).args(args).status().unwrap().success(), "{args:?}");
        sh(&base, &["init", "-q", "--bare", "remote.git"]);
        sh(&work, &["init", "-q", "-b", "main"]);
        sh(&work, &["config", "user.email", "t@example.com"]);
        sh(&work, &["config", "user.name", "T"]);
        sh(&work, &["config", "commit.gpgsign", "false"]);
        sh(&work, &["remote", "add", "origin", bare.to_str().unwrap()]);
        std::fs::write(work.join("a.rs"), "fn a() {}\n").unwrap();
        sh(&work, &["add", "."]);
        sh(&work, &["commit", "-q", "-m", "first"]);
        (work, base)
    }

    // D39: the office makes the copy for OpenCode, where Claude would.
    #[test]
    fn worktree_for_a_program_that_cant() {
        let (work, base) = repo("worktree");
        let dir = crate::agents::worktree_dir(&work, "work-a7f3c2");
        add_worktree(&work, &dir, "work-a7f3c2").unwrap();
        assert!(dir.join("a.rs").is_file());
        let s = snapshot(&dir, false).unwrap();
        assert_eq!(s.status.branch.as_deref(), Some("work-a7f3c2"));
        assert_eq!(snapshot(&work, true).unwrap().status.count(), 0, "the copy doesn't show in the desk's changes");
        // The same name again is git's error, said plainly.
        assert!(add_worktree(&work, &dir, "work-a7f3c2").is_err());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn stage_unstage_commit_and_push() {
        let (work, base) = repo("flow");
        std::fs::write(work.join("a.rs"), "fn a() {}\nfn b() {}\n").unwrap();
        std::fs::write(work.join("new file.txt"), "one\ntwo\nthree").unwrap();
        std::fs::create_dir_all(work.join(".claude/worktrees/x")).unwrap();
        std::fs::write(work.join(".claude/worktrees/x/f"), "x").unwrap();

        let s = snapshot(&work, true).unwrap();
        assert_eq!(s.status.branch.as_deref(), Some("main"));
        assert_eq!(s.status.upstream, None);
        assert_eq!(s.status.count(), 2, "the agents' copies are left out");
        assert_eq!(s.unstaged["a.rs"], Some((1, 0)));
        assert_eq!(s.unstaged["new file.txt"], Some((3, 0)));

        let d = file_diff(&work, "new file.txt", false, true).unwrap();
        assert_eq!(d.hunks[0].lines.len(), 3);

        stage(&work, &["a.rs".into(), "new file.txt".into()]).unwrap();
        let s = snapshot(&work, true).unwrap();
        assert_eq!(s.status.staged().count(), 2);
        assert_eq!(s.staged["a.rs"], Some((1, 0)));
        assert_eq!(file_diff(&work, "a.rs", true, false).unwrap().hunks.len(), 1);
        assert!(s.secrets.is_empty());
        std::fs::write(work.join(".env"), "API_KEY=live\n").unwrap();
        stage(&work, &[".env".into()]).unwrap();
        assert_eq!(snapshot(&work, true).unwrap().secrets, [".env"]);
        unstage(&work, &[".env".into()]).unwrap();
        std::fs::remove_file(work.join(".env")).unwrap();

        unstage(&work, &["new file.txt".into()]).unwrap();
        let s = snapshot(&work, true).unwrap();
        assert_eq!(s.status.staged().count(), 1);

        assert!(commit(&work, "Add b\n\nBecause.").is_ok());
        let s = snapshot(&work, true).unwrap();
        assert_eq!(s.status.staged().count(), 0);
        assert_eq!(s.status.count(), 1);

        push(&work, false).unwrap();
        let s = snapshot(&work, true).unwrap();
        assert_eq!(s.status.upstream.as_deref(), Some("origin/main"));
        assert_eq!(s.status.ahead, 0);

        let marks = file_marks(&work, "a.rs");
        assert!(marks.is_empty(), "committed: nothing changed since HEAD");
        std::fs::write(work.join("a.rs"), "fn a() {}\nfn b() {}\nfn c() {}\n").unwrap();
        assert_eq!(file_marks(&work, "a.rs").get(&3), Some(&git::Mark::Added));

        let files = list_files(&work, true, true);
        assert_eq!(files, ["a.rs", "new file.txt"]);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn failures_say_why() {
        let (work, base) = repo("fail");
        let e = commit(&work, "nothing staged").unwrap_err();
        assert!(!e.is_empty());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn messages_lose_fences() {
        assert_eq!(clean_message("```\nAdd b\n\nWhy.\n```\n"), "Add b\n\nWhy.");
        assert_eq!(clean_message("\"Fix it\""), "Fix it");
        // What `opencode run` prints around the answer (E6).
        assert_eq!(clean_message("\u{1b}[0m\n> build \u{b7} MiniMax-M4\nAdd login\n"), "Add login");
    }

    #[test]
    fn files_are_read_carefully() {
        let dir = std::env::temp_dir().join(format!("codes-hq-read-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("t.txt"), "hi").unwrap();
        std::fs::write(dir.join("b.bin"), [0u8, 1, 2]).unwrap();
        assert!(matches!(read_file(&dir.join("t.txt")), Opened::Text(t) if t == "hi"));
        assert!(matches!(read_file(&dir.join("b.bin")), Opened::Binary));
        assert!(matches!(read_file(&dir.join("none")), Opened::Failed(_)));
        assert_eq!(count_lines(&dir.join("t.txt")), Some(1));
        let mut walked = list_files(&dir, false, false);
        walked.sort();
        assert_eq!(walked, ["b.bin", "t.txt"]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
