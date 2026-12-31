//! Reading git's output for the Changes and Files views (E1, E2). Pure
//! functions: the app runs `git` and hands the bytes here.

use std::collections::HashMap;

/// What happened to a file, on one side (staged or not).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Modified,
    Added,
    Deleted,
    Renamed,
    /// Not tracked yet. Only ever on the unstaged side.
    Untracked,
    /// A merge conflict.
    Conflict,
}

impl Kind {
    /// The letter in the list: M, A, D, R, U for a conflict, A for untracked
    /// (it will be added, as in the design).
    pub fn letter(self) -> &'static str {
        match self {
            Kind::Modified => "M",
            Kind::Added | Kind::Untracked => "A",
            Kind::Deleted => "D",
            Kind::Renamed => "R",
            Kind::Conflict => "U",
        }
    }

    fn from_code(c: u8) -> Option<Kind> {
        match c {
            b'M' | b'T' => Some(Kind::Modified),
            b'A' | b'C' => Some(Kind::Added),
            b'D' => Some(Kind::Deleted),
            b'R' => Some(Kind::Renamed),
            b'U' => Some(Kind::Conflict),
            _ => None,
        }
    }
}

/// One changed file. A file can be both staged and changed again after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    /// The old name of a renamed file.
    pub orig: Option<String>,
    pub staged: Option<Kind>,
    pub unstaged: Option<Kind>,
    /// git's hashes of what is committed and staged, so an edit that keeps
    /// the same number of lines is still seen. Empty for untracked files.
    pub hashes: String,
}

impl Entry {
    /// The paths to hand git for one side: a rename on that side has two.
    pub fn paths(&self, staged: bool) -> Vec<String> {
        let kind = if staged { self.staged } else { self.unstaged };
        let orig = self.orig.clone().filter(|_| kind == Some(Kind::Renamed));
        std::iter::once(self.path.clone()).chain(orig).collect()
    }
}

/// `git status --porcelain=v2 -z --branch`, read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// `None` when HEAD is detached.
    pub branch: Option<String>,
    pub upstream: Option<String>,
    /// Commits not pushed / not pulled yet.
    pub ahead: u32,
    pub behind: u32,
    pub entries: Vec<Entry>,
}

impl Status {
    pub fn staged(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.staged.is_some())
    }

    pub fn unstaged(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.unstaged.is_some())
    }

    /// The number on the Changes tab: files with any change.
    pub fn count(&self) -> usize {
        self.entries.len()
    }

    /// The change of a file, for the Files tree: staged or not.
    pub fn kind_of(&self, path: &str) -> Option<Kind> {
        let e = self.entries.iter().find(|e| e.path == path)?;
        e.unstaged.or(e.staged)
    }

    /// Leaves out paths under `prefix` (the agents' copies in the desk folder).
    pub fn without(mut self, prefix: &str) -> Status {
        self.entries.retain(|e| !e.path.starts_with(prefix));
        self
    }
}

/// Reads `git status --porcelain=v2 -z --branch`.
pub fn parse_status(out: &[u8]) -> Status {
    let mut st = Status::default();
    let mut fields = out.split(|b| *b == 0).map(|f| String::from_utf8_lossy(f).into_owned());
    while let Some(rec) = fields.next() {
        if let Some(h) = rec.strip_prefix("# ") {
            let (key, val) = h.split_once(' ').unwrap_or((h, ""));
            match key {
                "branch.head" if val != "(detached)" => st.branch = Some(val.into()),
                "branch.upstream" => st.upstream = Some(val.into()),
                "branch.ab" => {
                    for part in val.split(' ') {
                        if let Some(n) = part.strip_prefix('+') {
                            st.ahead = n.parse().unwrap_or(0);
                        } else if let Some(n) = part.strip_prefix('-') {
                            st.behind = n.parse().unwrap_or(0);
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        let kind = rec.as_bytes().first().copied();
        match kind {
            Some(b'1') | Some(b'2') | Some(b'u') => {
                // Fields before the path: 1 → 8, 2 → 9 (the score), u → 10.
                let before = match kind {
                    Some(b'1') => 8,
                    Some(b'2') => 9,
                    _ => 10,
                };
                let parts: Vec<&str> = rec.splitn(before + 1, ' ').collect();
                let (Some(xy), Some(path)) = (parts.get(1), parts.get(before)) else { continue };
                let xy = xy.as_bytes();
                let (staged, unstaged) = if kind == Some(b'u') {
                    (None, Some(Kind::Conflict))
                } else {
                    (xy.first().and_then(|c| Kind::from_code(*c)), xy.get(1).and_then(|c| Kind::from_code(*c)))
                };
                // A rename's old name is the next NUL-separated field.
                let orig = if kind == Some(b'2') { fields.next() } else { None };
                // The last two (three in a conflict) fields before the path
                // and the rename score.
                let hashes = parts[if kind == Some(b'u') { 7..10 } else { 6..8 }].join(" ");
                st.entries.push(Entry { path: (*path).into(), orig, staged, unstaged, hashes });
            }
            Some(b'?') => {
                st.entries.push(Entry { path: rec[2..].into(), orig: None, staged: None, unstaged: Some(Kind::Untracked), hashes: String::new() });
            }
            _ => {}
        }
    }
    st
}

/// Lines added and removed per file; `None` for a binary file.
pub type Counts = HashMap<String, Option<(u32, u32)>>;

/// Reads `git diff --numstat -z`.
pub fn parse_numstat(out: &[u8]) -> Counts {
    let mut counts = Counts::new();
    let mut fields = out.split(|b| *b == 0).map(|f| String::from_utf8_lossy(f).into_owned());
    while let Some(rec) = fields.next() {
        let mut parts = rec.splitn(3, '\t');
        let (Some(a), Some(d), Some(path)) = (parts.next(), parts.next(), parts.next()) else { continue };
        // A rename leaves the path empty; old and new names follow.
        let path = if path.is_empty() {
            let _old = fields.next();
            match fields.next() {
                Some(new) => new,
                None => continue,
            }
        } else {
            path.to_string()
        };
        let n = a.parse().ok().zip(d.parse().ok());
        counts.insert(path, n);
    }
    counts
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Add,
    Del,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: u32,
    pub old_len: u32,
    pub new_start: u32,
    pub new_len: u32,
    /// What git names after the second `@@`: usually the function.
    pub section: String,
    pub lines: Vec<DiffLine>,
}

/// One file's diff.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileDiff {
    pub binary: bool,
    pub hunks: Vec<Hunk>,
}

/// `@@ -a,b +c,d @@ section` → (a, b, c, d, section).
fn hunk_header(line: &str) -> Option<(u32, u32, u32, u32, String)> {
    let rest = line.strip_prefix("@@ ")?;
    let (ranges, section) = rest.split_once(" @@")?;
    let (old, new) = ranges.split_once(' ')?;
    let range = |r: &str| -> Option<(u32, u32)> {
        let (s, l) = r.split_once(',').unwrap_or((r, "1"));
        Some((s.parse().ok()?, l.parse().ok()?))
    };
    let (a, b) = range(old.strip_prefix('-')?)?;
    let (c, d) = range(new.strip_prefix('+')?)?;
    Some((a, b, c, d, section.trim().to_string()))
}

/// Reads the unified diff of one file (`git diff -- <file>`).
pub fn parse_diff(text: &str) -> FileDiff {
    let mut diff = FileDiff::default();
    let (mut old, mut new) = (0u32, 0u32);
    for line in text.lines() {
        if let Some((a, b, c, d, section)) = hunk_header(line) {
            diff.hunks.push(Hunk { old_start: a, old_len: b, new_start: c, new_len: d, section, lines: vec![] });
            (old, new) = (a, c);
            continue;
        }
        let Some(h) = diff.hunks.last_mut() else {
            if line.starts_with("Binary files ") || line == "GIT binary patch" {
                diff.binary = true;
            }
            continue;
        };
        let (kind, body) = match line.as_bytes().first() {
            Some(b'+') => (LineKind::Add, &line[1..]),
            Some(b'-') => (LineKind::Del, &line[1..]),
            Some(b' ') => (LineKind::Context, &line[1..]),
            // "\ No newline at end of file"
            Some(b'\\') => continue,
            None => (LineKind::Context, ""),
            // The next file's header (several files in one diff).
            _ => continue,
        };
        let (o, n) = match kind {
            LineKind::Add => (None, Some(new)),
            LineKind::Del => (Some(old), None),
            LineKind::Context => (Some(old), Some(new)),
        };
        if kind != LineKind::Add {
            old += 1;
        }
        if kind != LineKind::Del {
            new += 1;
        }
        h.lines.push(DiffLine { kind, old: o, new: n, text: body.to_string() });
    }
    diff
}

/// A file name as git prints it in a diff: with a tab after it when it has
/// spaces, and in quotes with C escapes when it has odd characters.
fn unquote(name: &str) -> String {
    let name = name.trim_end_matches('\t');
    let Some(inner) = name.strip_prefix('"').and_then(|n| n.strip_suffix('"')) else { return name.to_string() };
    let mut out: Vec<u8> = vec![];
    let mut bytes = inner.bytes().peekable();
    while let Some(b) = bytes.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        match bytes.next() {
            Some(d @ b'0'..=b'7') => {
                let mut n = u32::from(d - b'0');
                for _ in 0..2 {
                    if let Some(d) = bytes.next_if(|d| (b'0'..=b'7').contains(d)) {
                        n = n * 8 + u32::from(d - b'0');
                    }
                }
                out.push(n as u8);
            }
            Some(b'a') => out.push(7),
            Some(b'b') => out.push(8),
            Some(b't') => out.push(b'\t'),
            Some(b'n') => out.push(b'\n'),
            Some(b'v') => out.push(11),
            Some(b'f') => out.push(12),
            Some(b'r') => out.push(b'\r'),
            Some(c) => out.push(c),
            None => {}
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Splits a diff of many files into each file's path and diff.
pub fn split_patch(text: &str) -> Vec<(String, FileDiff)> {
    let mut out = vec![];
    let mut chunks: Vec<String> = vec![];
    for line in text.lines() {
        if line.starts_with("diff --git ") {
            chunks.push(String::new());
        }
        if let Some(c) = chunks.last_mut() {
            c.push_str(line);
            c.push('\n');
        }
    }
    for chunk in chunks {
        let path_of = |line: &str, side: &str| {
            let name = chunk.lines().take_while(|l| !l.starts_with("@@ ")).find_map(|l| l.strip_prefix(line))?;
            unquote(name).strip_prefix(side).map(String::from)
        };
        let path = path_of("+++ ", "b/").or_else(|| path_of("--- ", "a/")).or_else(|| {
            // A binary file has no ---/+++ lines: take it from the header.
            let header = chunk.lines().next()?;
            match header.rsplit_once(" \"b/") {
                Some((_, p)) => Some(unquote(&format!("\"{p}"))),
                None => header.rsplit_once(" b/").map(|(_, p)| p.to_string()),
            }
        });
        if let Some(path) = path {
            out.push((path, parse_diff(&chunk)));
        }
    }
    out
}

/// A bar in the Files gutter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Added,
    Modified,
    /// Lines were removed just above this one.
    Removed,
}

/// The gutter bars of a file from `git diff -U0 HEAD -- <file>`, by line
/// number (from 1).
pub fn marks(diff: &FileDiff) -> HashMap<u32, Mark> {
    let mut out = HashMap::new();
    for h in &diff.hunks {
        if h.new_len == 0 {
            out.insert(h.new_start.max(1), Mark::Removed);
            continue;
        }
        let mark = if h.old_len == 0 { Mark::Added } else { Mark::Modified };
        for n in h.new_start..h.new_start + h.new_len {
            out.insert(n, mark);
        }
    }
    out
}

/// A file that usually holds secrets: `.env`, keys, credentials. Examples
/// and templates are fine.
pub fn secret_name(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    if ["example", "sample", "template", "dist"].iter().any(|w| name.ends_with(w)) {
        return false;
    }
    name == ".env"
        || name.starts_with(".env.")
        || name.ends_with(".pem")
        || name.ends_with(".key")
        || name.ends_with(".p12")
        || name.ends_with(".pfx")
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || name.starts_with("id_ecdsa")
        || name.starts_with("credentials")
        || name == ".netrc"
        || name == ".npmrc"
        || name == ".pgpass"
}

/// Words in a setting's name that mean its value is a secret.
const SECRET_WORDS: [&str; 7] = ["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "PRIVATE", "CREDENTIAL"];

/// Known shapes of real tokens.
const TOKEN_PREFIXES: [&str; 8] = ["sk-", "ghp_", "gho_", "ghs_", "github_pat_", "AKIA", "xoxb-", "xoxp-"];

/// The `NAME=value` or `name: value` split of a line, if it is one.
fn setting(line: &str) -> Option<(&str, &str)> {
    let t = line.trim_start();
    let t = t.strip_prefix("export ").unwrap_or(t);
    let at = t.find(['=', ':'])?;
    // `const API_KEY = …`: the name is the last word before the `=`.
    let name = t[..at].split_whitespace().last().unwrap_or("").trim_matches(['"', '\'']);
    let value = t[at + 1..].trim();
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-' || c == '.') || value.is_empty() {
        return None;
    }
    Some((name, value))
}

/// A line that looks like it sets a secret: `API_KEY=…`, a private key, a
/// known token.
pub fn secret_line(line: &str) -> bool {
    if line.contains("PRIVATE KEY-----") {
        return true;
    }
    if TOKEN_PREFIXES.iter().any(|p| line.split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-').any(|w| w.starts_with(p) && w.len() >= p.len() + 12)) {
        return true;
    }
    let Some((name, value)) = setting(line) else { return false };
    // Whole words only, so `monkey` isn't a key: `MAIL_API_KEY`, `apiToken`.
    let mut words: Vec<String> = vec![];
    let mut prev_lower = false;
    for c in name.chars() {
        if !c.is_alphanumeric() {
            words.push(String::new());
            prev_lower = false;
            continue;
        }
        if words.is_empty() || (c.is_uppercase() && prev_lower) {
            words.push(String::new());
        }
        words.last_mut().unwrap().push(c.to_ascii_uppercase());
        prev_lower = c.is_lowercase();
    }
    // `password: ""`, `token = null`, `KEY=${KEY}`: nothing to leak.
    let v = value.trim_matches(['"', '\'', ',', ';']);
    let placeholder = v.is_empty() || v == "null" || v == "None" || v.starts_with("${") || v.starts_with('<') || v.starts_with("process.env") || v.starts_with("env(");
    let secret = words.iter().any(|w| SECRET_WORDS.iter().any(|s| w == s || w.strip_suffix('S') == Some(s)));
    secret && !placeholder
}

/// The line with its secret value turned into dots: `DB_PASSWORD=•••`.
pub fn mask(line: &str) -> String {
    if line.contains("PRIVATE KEY-----") {
        return line.to_string();
    }
    match line.find(['=', ':']) {
        Some(at) if setting(line).is_some() => format!("{}{}", &line[..=at], "•".repeat(13)),
        _ => "•".repeat(line.chars().count().min(40)),
    }
}

/// The secrets a staged diff would commit: whether the file's name says so,
/// or any added line does.
pub fn has_secrets(path: &str, diff: &FileDiff) -> bool {
    secret_name(path) || diff.hunks.iter().flat_map(|h| &h.lines).any(|l| l.kind == LineKind::Add && secret_line(&l.text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_reads_branches_and_files() {
        let out = b"# branch.oid 1234\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0\
1 M. N... 100644 100644 100644 aaa bbb src/setup/CompanyForm.tsx\0\
1 .M N... 100644 100644 100644 aaa bbb src/api/companies.ts\0\
1 MM N... 100644 100644 100644 aaa bbb both.rs\0\
2 R. N... 100644 100644 100644 aaa bbb R100 new name.rs\0old name.rs\0\
u UU N... 100644 100644 100644 100644 a b c merge.rs\0\
? .env\0? has space/x y.txt\0";
        let st = parse_status(out);
        assert_eq!(st.branch.as_deref(), Some("main"));
        assert_eq!(st.upstream.as_deref(), Some("origin/main"));
        assert_eq!((st.ahead, st.behind), (2, 1));
        let paths: Vec<&str> = st.entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, ["src/setup/CompanyForm.tsx", "src/api/companies.ts", "both.rs", "new name.rs", "merge.rs", ".env", "has space/x y.txt"]);
        assert_eq!(st.entries[0].staged, Some(Kind::Modified));
        assert_eq!(st.entries[0].unstaged, None);
        assert_eq!(st.entries[1].staged, None);
        assert_eq!(st.entries[2].staged, Some(Kind::Modified));
        assert_eq!(st.entries[2].unstaged, Some(Kind::Modified));
        assert_eq!(st.entries[3].staged, Some(Kind::Renamed));
        assert_eq!(st.entries[3].orig.as_deref(), Some("old name.rs"));
        assert_eq!(st.entries[4].unstaged, Some(Kind::Conflict));
        assert_eq!([0, 3, 4, 5].map(|i| st.entries[i].hashes.as_str()), ["aaa bbb", "aaa bbb", "a b c", ""]);
        assert_eq!(st.entries[5].unstaged, Some(Kind::Untracked));
        assert_eq!(st.staged().count(), 3);
        assert_eq!(st.unstaged().count(), 5);
        assert_eq!(st.count(), 7);
        assert_eq!(st.kind_of("both.rs"), Some(Kind::Modified));
    }

    #[test]
    fn status_on_a_new_detached_or_upstreamless_branch() {
        let st = parse_status(b"# branch.oid (initial)\0# branch.head (detached)\0");
        assert_eq!(st.branch, None);
        assert_eq!(st.upstream, None);
        assert_eq!(st.ahead, 0);
        assert!(st.entries.is_empty());
    }

    #[test]
    fn the_agents_copies_are_left_out() {
        let st = parse_status(b"? .claude/worktrees/x/\0? a.rs\0").without(".claude/worktrees/");
        assert_eq!(st.entries.len(), 1);
    }

    #[test]
    fn numstat_with_renames_and_binaries() {
        let out = b"9\t2\tsrc/a.tsx\0-\t-\tlogo.png\0\x31\t0\t\0old.rs\0new.rs\0";
        let c = parse_numstat(out);
        assert_eq!(c["src/a.tsx"], Some((9, 2)));
        assert_eq!(c["logo.png"], None);
        assert_eq!(c["new.rs"], Some((1, 0)));
    }

    const DIFF: &str = "diff --git a/f.ts b/f.ts
index 1..2 100644
--- a/f.ts
+++ b/f.ts
@@ -10,4 +10,5 @@ export function CompanyForm() {
   const [draft, setDraft] = useState(company);
+  const [saving, setSaving] = useState(false);

-  old();
+  new1();
+  new2();
\\ No newline at end of file
";

    #[test]
    fn a_diff_becomes_hunks_with_line_numbers() {
        let d = parse_diff(DIFF);
        assert!(!d.binary);
        assert_eq!(d.hunks.len(), 1);
        let h = &d.hunks[0];
        assert_eq!(h.section, "export function CompanyForm() {");
        let nums: Vec<(LineKind, Option<u32>, Option<u32>)> = h.lines.iter().map(|l| (l.kind, l.old, l.new)).collect();
        assert_eq!(
            nums,
            [
                (LineKind::Context, Some(10), Some(10)),
                (LineKind::Add, None, Some(11)),
                (LineKind::Context, Some(11), Some(12)),
                (LineKind::Del, Some(12), None),
                (LineKind::Add, None, Some(13)),
                (LineKind::Add, None, Some(14)),
            ]
        );
        assert_eq!(h.lines[1].text, "  const [saving, setSaving] = useState(false);");
        assert_eq!(h.lines[2].text, "");
    }

    #[test]
    fn a_patch_splits_by_file() {
        let text = format!("{DIFF}diff --git a/.env b/.env\nnew file mode 100644\n--- /dev/null\n+++ b/.env\n@@ -0,0 +1 @@\n+KEY=1\ndiff --git a/gone.rs b/gone.rs\ndeleted file mode 100644\n--- a/gone.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n");
        let files = split_patch(&text);
        let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(names, ["f.ts", ".env", "gone.rs"]);
        assert_eq!(files[1].1.hunks[0].lines[0].text, "KEY=1");
    }

    #[test]
    fn a_patch_with_odd_names() {
        let text = "diff --git a/my notes b/my notes\n--- a/my notes\t\n+++ b/my notes\t\n@@ -1 +1 @@\n-a\n+b\n\
diff --git \"a/q\\\"\\303\\251\" \"b/q\\\"\\303\\251\"\n--- /dev/null\n+++ \"b/q\\\"\\303\\251\"\n@@ -0,0 +1 @@\n+b\n\
diff --git \"a/k\\t.p12\" \"b/k\\t.p12\"\nBinary files /dev/null and \"b/k\\t.p12\" differ\n";
        let names: Vec<String> = split_patch(text).into_iter().map(|f| f.0).collect();
        assert_eq!(names, ["my notes", "q\"\u{e9}", "k\t.p12"]);
    }

    #[test]
    fn binary_diffs_are_marked() {
        assert!(parse_diff("diff --git a/x b/x\nBinary files a/x and b/x differ\n").binary);
    }

    #[test]
    fn gutter_marks_from_a_zero_context_diff() {
        let d = parse_diff("@@ -3,0 +4,2 @@\n+a\n+b\n@@ -10 +12 @@\n-x\n+y\n@@ -20,2 +21,0 @@\n-p\n-q\n");
        let m = marks(&d);
        assert_eq!(m[&4], Mark::Added);
        assert_eq!(m[&5], Mark::Added);
        assert_eq!(m[&12], Mark::Modified);
        assert_eq!(m[&21], Mark::Removed);
        assert_eq!(m.len(), 4);
    }

    #[test]
    fn secret_files_by_name() {
        assert!(secret_name(".env"));
        assert!(secret_name("api/.env.production"));
        assert!(secret_name("certs/server.key"));
        assert!(secret_name("id_ed25519"));
        assert!(!secret_name(".env.example"));
        assert!(!secret_name("environment.ts"));
        assert!(!secret_name("keyboard.rs"));
    }

    #[test]
    fn secret_lines() {
        assert!(secret_line("MAIL_API_KEY=abc123"));
        assert!(secret_line("export DB_PASSWORD='hunter2'"));
        assert!(secret_line("  \"apiToken\": \"x9\","));
        assert!(secret_line("-----BEGIN OPENSSH PRIVATE KEY-----"));
        assert!(secret_line("let t = \"ghp_abcdefghijklmnop1234\";"));
        assert!(!secret_line("PASSWORD="));
        assert!(!secret_line("API_KEY=${API_KEY}"));
        assert!(!secret_line("const key = process.env.KEY;"));
        assert!(!secret_line("let monkey = 3;"));
        assert!(!secret_line("keyboard: qwerty"));
        assert!(secret_line("privateKey: abc"));
        assert!(!secret_line("// set your password here"));
    }

    #[test]
    fn masking_keeps_the_name() {
        assert_eq!(mask("DB_PASSWORD=hunter2"), format!("DB_PASSWORD={}", "•".repeat(13)));
        assert_eq!(mask("abc"), "•••");
    }

    #[test]
    fn a_staged_env_file_has_secrets() {
        let d = parse_diff("@@ -1,0 +1 @@\n+A=1\n");
        assert!(has_secrets(".env", &d));
        assert!(!has_secrets("a.rs", &d));
        let d = parse_diff("@@ -1,0 +1 @@\n+const API_KEY = \"live\";\n");
        assert!(has_secrets("a.ts", &d));
    }
}
