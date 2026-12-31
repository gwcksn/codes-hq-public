//! Running `git` for the Changes and Files views (E1, E2). Every function
//! here blocks: call it through `cx.background_executor().spawn`, never on
//! the UI thread. What git prints is read by `codes_hq_model::git`.

use codes_hq_model::{Account, Program};
use codes_hq_model::git::{self, Counts, FileDiff, Status};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant, SystemTime};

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

/// `git` for a call that names files: `app/[id]` must not also match
/// `app/i`. Not for all calls, as the repository's hooks would inherit it.
fn git_on_paths(folder: &Path) -> Command {
    let mut c = git(folder);
    c.env("GIT_LITERAL_PATHSPECS", "1");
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

/// The repository's top folder, which git's status and diff paths start
/// from, and `folder`'s path below it (`pkg/`, or "" at the top).
fn top(folder: &Path) -> Result<(PathBuf, String), String> {
    let out = run(git(folder).args(["rev-parse", "--show-cdup", "--show-prefix"]))?;
    let out = String::from_utf8_lossy(&out);
    let mut lines = out.lines();
    let cdup = lines.next().unwrap_or("");
    Ok((folder.join(cdup), lines.next().unwrap_or("").to_string()))
}

/// A commit that isn't pushed yet, as Changes lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub id: String,
    pub subject: String,
    /// "2 hours ago", in git's words.
    pub age: String,
}

/// How many unpushed commits are listed; the count is always the true one.
pub const MAX_COMMITS: usize = 50;

/// How many untracked files get their lines counted. A new project without
/// a `.gitignore` can have tens of thousands, read every few seconds.
const MAX_COUNTED: usize = 500;

/// What a changed file looked like: git's hashes, and the time and size of
/// the file on disk.
pub type Version = (String, Option<(SystemTime, u64)>);

/// A folder's changes, as the Changes list shows them.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub status: Status,
    pub staged: Counts,
    /// Untracked files past `MAX_COUNTED` aren't in here.
    pub unstaged: Counts,
    versions: HashMap<String, Version>,
    /// Staged files that look like they hold secrets (SPEC §8b).
    pub secrets: Vec<String>,
    /// Commits not pushed yet, newest first, at most `MAX_COMMITS`.
    pub unpushed: Vec<Commit>,
    pub unpushed_count: usize,
    /// What they're measured against ("origin/main"); `None` when the branch
    /// was never pushed, or its remote branch is gone.
    pub pushes_to: Option<String>,
    /// The folder's path inside the repository; the paths above start at its top.
    pub prefix: String,
}

impl Snapshot {
    /// Differs whenever the file's content may have; `None` when git sees no
    /// change in it. The line counts alone miss an edit that keeps them.
    pub fn version(&self, path: &str) -> Option<Version> {
        self.versions.get(path).cloned()
    }
}

/// The folder's status and the `+a −d` of every file. Doesn't take git's
/// lock, so it never gets in an agent's way.
pub fn snapshot(folder: &Path, hide_worktrees: bool) -> Result<Snapshot, String> {
    let (top, prefix) = top(folder)?;
    let folder = top.as_path();
    let out = run(git(folder).env("GIT_OPTIONAL_LOCKS", "0").args(["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=all"]))?;
    let mut status = git::parse_status(&out);
    if hide_worktrees {
        // Claude makes its copies at the top, the office in the desk folder.
        status = status.without(WORKTREES).without(&format!("{prefix}{WORKTREES}"));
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
    for e in status.entries.iter().filter(|e| e.unstaged == Some(git::Kind::Untracked)).take(MAX_COUNTED) {
        unstaged.insert(e.path.clone(), count_lines(&folder.join(&e.path)).map(|n| (n, 0)));
    }
    let on_disk = |path: &str| {
        let m = std::fs::symlink_metadata(folder.join(path)).ok()?;
        Some((m.modified().ok()?, m.len()))
    };
    let versions = status.entries.iter().map(|e| (e.path.clone(), (e.hashes.clone(), on_disk(&e.path)))).collect();
    let secrets = if status.staged().next().is_some() {
        let patch = run(git(folder).env("GIT_OPTIONAL_LOCKS", "0").args(["-c", "core.quotePath=false", "diff", "--cached", "-U0", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/"])).unwrap_or_default();
        git::split_patch(&String::from_utf8_lossy(&patch)).into_iter().filter(|(p, d)| git::has_secrets(p, d)).map(|(p, _)| p).collect()
    } else {
        vec![]
    };
    let (unpushed, unpushed_count, tracked) = if status.branch.is_some() { unpushed(folder) } else { Default::default() };
    let pushes_to = status.upstream.clone().filter(|_| tracked);
    Ok(Snapshot { status, staged, unstaged, versions, secrets, unpushed, unpushed_count, pushes_to, prefix })
}

/// The commits of the open branch its remote doesn't have, as far as git
/// knows without asking the remote, their number, and whether the branch has
/// a remote branch to compare with. Without one it's the commits no remote
/// has; without any remote there's nowhere to push, so none.
fn unpushed(folder: &Path) -> (Vec<Commit>, usize, bool) {
    let read = |args: &[&str]| run(git(folder).env("GIT_OPTIONAL_LOCKS", "0").args(args)).map(|o| String::from_utf8_lossy(&o).into_owned());
    let max = format!("-n{MAX_COMMITS}");
    let log = |range: &[&str]| read(&[&["log", "-z", &max, "--no-show-signature", "--format=%h%x1f%cr%x1f%s"], range].concat());
    let tracked: &[&str] = &["@{upstream}..HEAD", "--"];
    let untracked: &[&str] = &["HEAD", "--not", "--remotes", "--"];
    let (out, range, has) = match log(tracked) {
        Ok(out) => (out, tracked, true),
        Err(_) if read(&["remote"]).is_ok_and(|r| !r.trim().is_empty()) => (log(untracked).unwrap_or_default(), untracked, false),
        Err(_) => return Default::default(),
    };
    let list: Vec<Commit> = out
        .split('\0')
        .filter_map(|line| {
            let mut f = line.splitn(3, '\x1f');
            Some(Commit { id: f.next()?.into(), age: f.next()?.into(), subject: f.next()?.into() })
        })
        .collect();
    let count = if list.len() < MAX_COMMITS {
        list.len()
    } else {
        read(&[&["rev-list", "--count"], range].concat()).ok().and_then(|n| n.trim().parse().ok()).unwrap_or(list.len())
    };
    (list, count, has)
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
    let (top, _) = top(folder)?;
    let folder = top.as_path();
    let mut c = git_on_paths(folder);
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
    let out = run(git_on_paths(folder).env("GIT_OPTIONAL_LOCKS", "0").args(["diff", "-U0", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/", "HEAD", "--", path]));
    out.map(|o| git::marks(&git::parse_diff(&String::from_utf8_lossy(&o)))).unwrap_or_default()
}

/// `git add` these paths (new, changed or deleted).
pub fn stage(folder: &Path, paths: &[String]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    run(git_on_paths(&top(folder)?.0).args(["add", "-A", "--"]).args(paths)).map(drop)
}

/// Takes these paths out of the next commit; the files keep their changes.
pub fn unstage(folder: &Path, paths: &[String]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let folder = &top(folder)?.0;
    match run(git_on_paths(folder).args(["restore", "--staged", "--"]).args(paths)) {
        Ok(_) => Ok(()),
        // A repository with no commit yet has nothing to restore from.
        Err(_) => run(git_on_paths(folder).args(["rm", "--cached", "-r", "-q", "--"]).args(paths)).map(drop),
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
    let out = wait_at_most(child, MESSAGE_TIMEOUT)?;
    let _ = writer.join();
    if !out.status.success() {
        let why = complaint(&out.stderr);
        return Err(format!("Couldn't write a message: {why}"));
    }
    let msg = clean_message(&String::from_utf8_lossy(&out.stdout));
    if msg.is_empty() { Err("The account wrote no message".into()) } else { Ok(msg) }
}

const MESSAGE_TIMEOUT: Duration = Duration::from_secs(90);

/// `wait_with_output` with a limit: the program is killed when it's up.
fn wait_at_most(mut child: Child, limit: Duration) -> Result<Output, String> {
    // Read on threads, so a full pipe never stops the program. A channel, not
    // a join: something it started may hold the pipe open after it's gone.
    fn drain(mut pipe: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            let _ = tx.send(buf);
        });
        rx
    }
    let stdout = drain(child.stdout.take().expect("piped"));
    let stderr = drain(child.stderr.take().expect("piped"));
    let end = Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if Instant::now() >= end {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("No message after {} s, so it was stopped", limit.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let read = |rx: Receiver<Vec<u8>>| rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    Ok(Output { status, stdout: read(stdout), stderr: read(stderr) })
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

/// What git ignores in the folder, for Show ignored. A folder that is ignored
/// as a whole is one entry ending in `/` (`target/` can hold a great many
/// files); what's in it is read only while it is in `open`.
pub fn ignored_files(folder: &Path, open: &HashSet<String>, hide_worktrees: bool) -> Vec<String> {
    let args = ["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory", "--no-empty-directory"];
    let mut files: Vec<String> = run(git(folder).env("GIT_OPTIONAL_LOCKS", "0").args(args))
        .map(|o| o.split(|b| *b == 0).filter(|f| !f.is_empty()).map(|f| String::from_utf8_lossy(f).into_owned()).collect())
        .unwrap_or_default();
    let mut at = 0;
    while at < files.len() && files.len() < MAX_TREE {
        let dir = files[at].clone();
        at += 1;
        if !dir.strip_suffix('/').is_some_and(|d| open.contains(d)) {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(folder.join(&dir)) else { continue };
        for e in rd.flatten().take(MAX_TREE - files.len()) {
            let name = e.file_name().to_string_lossy().into_owned();
            match e.file_type() {
                Ok(t) if t.is_dir() => files.push(format!("{dir}{name}/")),
                Ok(_) => files.push(format!("{dir}{name}")),
                Err(_) => {}
            }
        }
    }
    if hide_worktrees {
        files.retain(|f| !f.starts_with(WORKTREES));
    }
    files
}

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
    fn a_desk_in_a_subfolder_stages_exactly_the_file() {
        let (work, base) = repo("sub");
        let desk = work.join("pkg");
        for dir in ["app/[id]", "app/i"] {
            std::fs::create_dir_all(desk.join(dir)).unwrap();
            std::fs::write(desk.join(dir).join("p"), "one\n").unwrap();
        }
        let s = snapshot(&desk, true).unwrap();
        assert_eq!(s.prefix, "pkg/");
        assert_eq!(s.unstaged["pkg/app/[id]/p"], Some((1, 0)));
        assert_eq!(file_diff(&desk, "pkg/app/[id]/p", false, true).unwrap().hunks.len(), 1);
        stage(&desk, &["pkg/app/[id]/p".into()]).unwrap();
        let staged: Vec<String> = snapshot(&desk, true).unwrap().status.staged().map(|e| e.path.clone()).collect();
        assert_eq!(staged, ["pkg/app/[id]/p"]);
        unstage(&desk, &staged).unwrap();
        assert_eq!(snapshot(&desk, true).unwrap().status.staged().count(), 0);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_renamed_file_edited_again_can_be_staged() {
        let (work, base) = repo("renamed");
        std::fs::write(work.join("a.rs"), "one\ntwo\nthree\nfour\nfive\n").unwrap();
        run(git(&work).args(["commit", "-qam", "lines"])).unwrap();
        run(git(&work).args(["mv", "a.rs", "b.rs"])).unwrap();
        std::fs::write(work.join("b.rs"), "one\ntwo\nthree\nfour\nfive\nsix\n").unwrap();
        let entry = || snapshot(&work, true).unwrap().status.entries[0].clone();
        stage(&work, &entry().paths(false)).unwrap();
        assert_eq!((entry().staged, entry().unstaged), (Some(git::Kind::Renamed), None));
        // Unstaging takes both names out.
        unstage(&work, &entry().paths(true)).unwrap();
        assert_eq!(snapshot(&work, true).unwrap().status.staged().count(), 0);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn secrets_are_found_whatever_the_file_is_called() {
        let (work, base) = repo("secretnames");
        let names = ["caf\u{e9}.txt", "my notes.txt", "say \"hi\".txt"];
        for n in names {
            std::fs::write(work.join(n), "API_KEY=abcdefgh12345\n").unwrap();
        }
        run(git(&work).args(["add", "."])).unwrap();
        let s = snapshot(&work, true).unwrap();
        assert_eq!(s.secrets, names);
        unstage(&work, &s.secrets).unwrap();
        assert_eq!(snapshot(&work, true).unwrap().status.staged().count(), 0);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn an_edit_with_the_same_line_counts_is_a_new_version() {
        let (work, base) = repo("version");
        let version = |text: &str, stage: bool| {
            std::fs::write(work.join("a.rs"), text).unwrap();
            if stage {
                run(git(&work).args(["add", "."])).unwrap();
            }
            snapshot(&work, true).unwrap().version("a.rs")
        };
        assert_eq!(snapshot(&work, true).unwrap().version("a.rs"), None);
        let first = version("fn x() {}\n", false);
        assert_eq!(first, snapshot(&work, true).unwrap().version("a.rs"), "unchanged");
        assert_ne!(first, version("fn yy() {}\n", false));
        let staged = version("fn x() {}\n", true).unwrap().0;
        assert_ne!(staged, version("fn y() {}\n", true).unwrap().0, "staged: by hash");
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn only_so_many_untracked_files_are_counted() {
        let (work, base) = repo("many");
        for i in 0..MAX_COUNTED + 5 {
            std::fs::write(work.join(format!("n{i}")), "x\n").unwrap();
        }
        let s = snapshot(&work, true).unwrap();
        assert_eq!((s.status.count(), s.unstaged.len()), (MAX_COUNTED + 5, MAX_COUNTED));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_program_that_hangs_is_stopped() {
        let child = Command::new("sleep").arg("30").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        assert!(wait_at_most(child, Duration::from_millis(100)).is_err());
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
        assert_eq!(s.unpushed[0].subject, "Add b");
        assert_eq!((s.unpushed_count, s.pushes_to), (s.unpushed.len(), None), "never pushed");

        push(&work, false).unwrap();
        let s = snapshot(&work, true).unwrap();
        assert_eq!(s.status.upstream.as_deref(), Some("origin/main"));
        assert_eq!(s.status.ahead, 0);
        assert_eq!((s.unpushed_count, s.pushes_to.as_deref()), (0, Some("origin/main")));

        // More than the list holds: the count stays true.
        let git_ok = |args: &[&str]| run(git(&work).args(args)).map(drop).unwrap();
        for i in 0..MAX_COMMITS + 2 {
            git_ok(&["commit", "-q", "--allow-empty", "-m", &format!("Empty {i}")]);
        }
        let s = snapshot(&work, true).unwrap();
        assert_eq!((s.unpushed.len(), s.unpushed_count), (MAX_COMMITS, MAX_COMMITS + 2));
        assert_eq!(s.unpushed[0].subject, format!("Empty {}", MAX_COMMITS + 1), "newest first");
        // A new branch, like an agent's own copy: what no remote has.
        git_ok(&["checkout", "-q", "-b", "side", "origin/main", "--no-track"]);
        git_ok(&["commit", "-q", "--allow-empty", "-m", "On the side"]);
        let s = snapshot(&work, true).unwrap();
        assert_eq!((s.unpushed_count, s.unpushed[0].subject.as_str()), (1, "On the side"));
        // Its remote branch is gone: the same as never pushed.
        push(&work, false).unwrap();
        git_ok(&["update-ref", "-d", "refs/remotes/origin/side"]);
        let s = snapshot(&work, true).unwrap();
        assert_eq!((s.unpushed_count, s.pushes_to), (1, None));
        git_ok(&["checkout", "-q", "--detach"]);
        assert_eq!(snapshot(&work, true).unwrap().unpushed_count, 0);
        git_ok(&["checkout", "-q", "main"]);
        git_ok(&["remote", "remove", "origin"]);
        assert_eq!(snapshot(&work, true).unwrap().unpushed_count, 0, "nowhere to push");

        let marks = file_marks(&work, "a.rs");
        assert!(marks.is_empty(), "committed: nothing changed since HEAD");
        std::fs::write(work.join("a.rs"), "fn a() {}\nfn b() {}\nfn c() {}\n").unwrap();
        assert_eq!(file_marks(&work, "a.rs").get(&3), Some(&git::Mark::Added));

        let files = list_files(&work, true, true);
        assert_eq!(files, ["a.rs", "new file.txt"]);

        // Show ignored: an ignored folder is one entry until it's opened.
        std::fs::write(work.join(".gitignore"), "build/\n*.log\n").unwrap();
        std::fs::create_dir_all(work.join("build/deep")).unwrap();
        std::fs::write(work.join("build/deep/out.bin"), "x").unwrap();
        std::fs::write(work.join("run.log"), "x").unwrap();
        let mut ignored = ignored_files(&work, &Default::default(), true);
        ignored.sort();
        assert_eq!(ignored, ["build/", "run.log"]);
        let open = ["build".to_string(), "build/deep".to_string()].into();
        let inside = ignored_files(&work, &open, true);
        assert!(inside.contains(&"build/deep/out.bin".to_string()), "{inside:?}");
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn failures_say_why() {
        let (work, base) = repo("fail");
        let e = commit(&work, "nothing staged").unwrap_err();
        assert!(!e.is_empty());
        // A remote but no commits yet: nothing to list, and no error.
        run(git(&work).args(["init", "-q", "fresh"])).unwrap();
        let fresh = work.join("fresh");
        run(git(&fresh).args(["remote", "add", "origin", ".."])).unwrap();
        assert_eq!(snapshot(&fresh, true).unwrap().unpushed_count, 0);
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
