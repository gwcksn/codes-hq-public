//! The Files view (E2, SPEC §8b): the folder tree, tabs of open files, the
//! code with change bars, and Open in editor.

use super::{Body, OpenFile, WorkView, button, empty, letter_color};
use crate::code::{self, lines};
use crate::git::Snapshot;
use crate::theme::{self, FONT_MONO};
use codes_hq_model::git::Kind;
use gpui::{AnyElement, Context, UniformListScrollHandle, Window, div, prelude::*, px, rgb, uniform_list};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Open files at most; opening another closes the oldest.
const MAX_OPEN: usize = 8;
const TREE_W: f32 = 250.;
const ROW_H: f32 = 25.;

/// One line of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TreeRow {
    pub depth: usize,
    pub name: String,
    /// The file's path, or the folder's (no trailing `/`).
    pub path: String,
    pub dir: bool,
    pub open: bool,
}

#[derive(Default)]
struct Node {
    dirs: BTreeMap<String, Node>,
    files: Vec<String>,
}

/// Sorts like the design: `.env` before `index.html`, case ignored.
fn key(name: &str) -> String {
    name.to_lowercase()
}

/// The rows on screen: folders first, then files, at each level. A folder's
/// contents show only while it is open (in `expanded`).
pub(super) fn tree_rows(files: &[String], expanded: &HashSet<String>) -> Vec<TreeRow> {
    let mut root = Node::default();
    for f in files {
        let mut node = &mut root;
        let mut parts = f.split('/').peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                // A trailing `/` names a folder not read yet: nothing to add.
                if !part.is_empty() {
                    node.files.push(part.to_string());
                }
            } else {
                node = node.dirs.entry(part.to_string()).or_default();
            }
        }
    }
    fn walk(node: &Node, prefix: &str, depth: usize, expanded: &HashSet<String>, out: &mut Vec<TreeRow>) {
        let mut dirs: Vec<(&String, &Node)> = node.dirs.iter().collect();
        dirs.sort_by_key(|(n, _)| key(n));
        for (name, child) in dirs {
            let path = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            let open = expanded.contains(&path);
            out.push(TreeRow { depth, name: name.clone(), path: path.clone(), dir: true, open });
            if open {
                walk(child, &path, depth + 1, expanded, out);
            }
        }
        let mut files: Vec<&String> = node.files.iter().collect();
        files.sort_by_key(|n| key(n));
        for name in files {
            let path = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            out.push(TreeRow { depth, name: name.clone(), path, dir: false, open: false });
        }
    }
    let mut out = vec![];
    walk(&root, "", 0, expanded, &mut out);
    out
}

/// The folders above a path: `src/a/b.rs` → `src`, `src/a`.
fn parents(path: &str) -> impl Iterator<Item = String> + '_ {
    path.match_indices('/').map(move |(i, _)| path[..i].to_string())
}

/// A path safe to hand to the shell: `'it'\''s.rs'`.
fn quote(path: &str) -> String {
    format!("'{}'", path.replace('\'', "'\\''"))
}

impl WorkView {
    pub(super) fn files(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let hq = self.hq.read(cx);
        let Some((folder, hide)) = hq.work_folder() else { return div().into_any_element() };
        let is_git = hq.git.get(&folder).copied();
        let snap = hq.snaps.get(&folder).cloned();
        if is_git.is_none() {
            return empty("Reading files…", "");
        }
        self.switch_folder(&folder);
        self.load_tree(&folder, is_git == Some(true), hide, snap.as_ref(), cx);
        self.refresh_open(snap.as_ref(), cx);
        let p = theme::pal();
        let tree = self.tree_view(snap.clone(), cx);
        let switch = (is_git == Some(true)).then(|| self.ignored_switch(cx));
        let code = self.code_view(cx);
        div()
            .size_full()
            .flex()
            .flex_row()
            .gap(px(8.))
            .p(px(8.))
            .child(
                div()
                    .w(px(TREE_W))
                    .flex_none()
                    .h_full()
                    .flex()
                    .flex_col()
                    .children(switch)
                    .child(div().flex_1().min_h_0().child(tree)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(p.term_border))
                    .bg(rgb(p.term_bg))
                    .overflow_hidden()
                    .child(code),
            )
            .into_any_element()
    }

    /// The Show ignored switch above the tree (a repository only).
    fn ignored_switch(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = theme::pal();
        let on = self.show_ignored;
        div()
            .id("show-ignored")
            .flex_none()
            .h(px(28.))
            .px(px(8.))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(5.))
            .text_size(px(12.))
            .text_color(rgb(p.term_muted))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(p.term_line)))
            .on_click(cx.listener(|me, _, _, cx| {
                me.show_ignored = !me.show_ignored;
                me.tree_stale = true;
                cx.notify();
            }))
            .child("Show ignored")
            .child(
                div()
                    .w(px(30.))
                    .h(px(16.))
                    .p(px(2.))
                    .rounded_full()
                    .flex()
                    .when(on, |d| d.justify_end())
                    .bg(rgb(if on { 0xA98BFF } else { p.term_border }))
                    .child(div().size(px(12.)).rounded_full().bg(rgb(p.term_bg))),
            )
            .into_any_element()
    }

    /// Another desk or agent copy: keep this folder's open files for later
    /// and bring back that one's.
    fn switch_folder(&mut self, folder: &Path) {
        let current = self.tree.as_ref().map(|t| t.0.clone()).or_else(|| self.tree_loading.clone());
        if current.as_deref() == Some(folder) || current.is_none() && self.open.is_empty() {
            return;
        }
        if let Some(old) = current {
            let open = std::mem::take(&mut self.open);
            let expanded = std::mem::take(&mut self.expanded);
            self.kept.insert(old, (open, self.active, expanded));
        }
        let (open, active, expanded) = self.kept.remove(folder).unwrap_or_default();
        self.open = open;
        self.active = active;
        self.expanded = expanded;
        self.tree = None;
        self.tree_loading = None;
        self.rows = Arc::new(vec![]);
    }

    /// Reads the file list in the background: when the folder changes, and
    /// when git's list of changed files does (an agent made a file).
    fn load_tree(&mut self, folder: &Path, is_git: bool, hide: bool, snap: Option<&Snapshot>, cx: &mut Context<Self>) {
        let missing_new = snap.is_some_and(|s| {
            let listed = self.tree.as_ref().map(|t| &t.1);
            s.status.entries.iter().filter(|e| e.unstaged == Some(Kind::Untracked)).any(|e| e.path.strip_prefix(&s.prefix).is_some_and(|p| listed.is_some_and(|l| l.binary_search_by(|f| f.as_str().cmp(p)).is_err())))
        });
        let have = self.tree.as_ref().is_some_and(|t| t.0 == folder);
        if (have && !missing_new && !self.tree_stale) || self.tree_loading.as_deref() == Some(folder) {
            return;
        }
        self.tree_stale = false;
        let open = self.show_ignored.then(|| self.expanded.clone()).filter(|_| is_git);
        let first = !have;
        self.tree_loading = Some(folder.to_path_buf());
        let changed: Vec<String> = snap.map(|s| s.status.entries.iter().filter_map(|e| e.path.strip_prefix(&s.prefix).map(String::from)).collect()).unwrap_or_default();
        let f = folder.to_path_buf();
        cx.spawn(async move |this, cx| {
            let g = f.clone();
            let (list, ignored) = cx
                .background_executor()
                .spawn(async move {
                    let mut list = crate::git::list_files(&g, is_git, hide);
                    let mut ignored = HashSet::new();
                    if let Some(open) = open {
                        let mut more = crate::git::ignored_files(&g, &open, hide);
                        // The project's own files come first under the limit.
                        more.truncate(crate::git::MAX_TREE.saturating_sub(list.len()));
                        ignored.extend(more.iter().map(|f| f.trim_end_matches('/').to_string()));
                        list.extend(more);
                        list.sort();
                        list.dedup();
                    }
                    (list, ignored)
                })
                .await;
            let _ = this.update(cx, |me, cx| {
                if me.tree_loading.as_deref() != Some(f.as_path()) {
                    return;
                }
                me.tree_loading = None;
                // The first time, open the folders that hold changes.
                if first && me.expanded.is_empty() {
                    for c in &changed {
                        me.expanded.extend(parents(c));
                    }
                }
                me.tree = Some((f, Arc::new(list)));
                me.ignored = Arc::new(ignored);
                me.rebuild_rows();
                cx.notify();
            });
        })
        .detach();
    }

    fn rebuild_rows(&mut self) {
        if let Some((_, list)) = &self.tree {
            self.rows = Arc::new(tree_rows(list, &self.expanded));
        }
    }

    fn tree_view(&mut self, snap: Option<Snapshot>, cx: &mut Context<Self>) -> AnyElement {
        if self.tree.is_none() {
            return empty("Reading files…", "");
        }
        if self.rows.is_empty() {
            return empty("No files", "");
        }
        let rows = self.rows.clone();
        let ignored = self.ignored.clone();
        let active = self.open.get(self.active).map(|f| f.path.clone());
        let this = cx.entity().downgrade();
        uniform_list("tree", rows.len(), move |range, _, _| {
            let p = theme::pal();
            range
                .map(|ix| {
                    let r = &rows[ix];
                    let kind = if r.dir { None } else { snap.as_ref().and_then(|s| s.status.kind_of(&format!("{}{}", s.prefix, r.path))) };
                    let on = active.as_deref() == Some(r.path.as_str());
                    let color = kind.map_or(if r.dir { p.term_text } else { p.term_fg }, letter_color);
                    let dim = ignored.contains(&r.path) || parents(&r.path).any(|d| ignored.contains(&d));
                    let color = if dim { p.term_muted } else { color };
                    let (path, dir) = (r.path.clone(), r.dir);
                    let this = this.clone();
                    div()
                        .id(("tree-row", ix))
                        .h(px(ROW_H))
                        .flex()
                        .items_center()
                        .pl(px(8. + r.depth as f32 * 14.))
                        .pr(px(8.))
                        .rounded(px(5.))
                        .when(on, |d| d.bg(rgb(p.term_panel)))
                        .when(!on, |d| d.hover(|s| s.bg(rgb(p.term_line))))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let path = path.clone();
                            let _ = this.update(cx, |me, cx| {
                                if dir {
                                    if !me.expanded.remove(&path) {
                                        me.expanded.insert(path);
                                        // An ignored folder is read when opened.
                                        me.tree_stale |= me.show_ignored;
                                    }
                                    me.rebuild_rows();
                                } else {
                                    me.open_file(&path, cx);
                                }
                                cx.notify();
                            });
                        })
                        .child(
                            div()
                                .w(px(14.))
                                .flex_none()
                                .text_size(px(10.))
                                .text_color(rgb(p.term_muted))
                                .child(if !r.dir { "" } else if r.open { "▾" } else { "▸" }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_color(rgb(color))
                                .when(r.dir, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
                                .child(r.name.clone()),
                        )
                        .when_some(kind, |d, k| {
                            d.child(div().flex_none().font_family(FONT_MONO).text_size(px(11.)).text_color(rgb(letter_color(k))).child(k.letter()))
                        })
                })
                .collect::<Vec<_>>()
        })
        .size_full()
        .track_scroll(&self.tree_scroll)
        .into_any_element()
    }

    /// Opens a file in a tab (or goes to its tab).
    fn open_file(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some((folder, _)) = self.hq.read(cx).work_folder() else { return };
        if let Some(i) = self.open.iter().position(|f| f.path == path && f.folder == folder) {
            self.active = i;
            return;
        }
        if self.open.len() >= MAX_OPEN {
            self.open.remove(0);
        }
        self.open.push(OpenFile {
            folder: folder.clone(),
            path: path.to_string(),
            body: Body::Loading,
            language: String::new(),
            lines: 0,
            scroll: UniformListScrollHandle::new(),
            sig: None,
        });
        self.active = self.open.len() - 1;
        self.load_file(folder, path.to_string(), cx);
    }

    /// Reads and colours a file in the background.
    fn load_file(&mut self, folder: PathBuf, path: String, cx: &mut Context<Self>) {
        let look = theme::look();
        let is_git = self.hq.read(cx).git.get(&folder) == Some(&true);
        let (f, p) = (folder.clone(), path.clone());
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    match crate::git::read_file(&crate::git::full(&f, &p)) {
                        crate::git::Opened::Text(text) => {
                            let marks = if is_git { crate::git::file_marks(&f, &p) } else { Default::default() };
                            let language = code::language(&p, text.lines().next().unwrap_or(""));
                            let doc = lines::file_doc(&p, &text, &marks, look);
                            let n = doc.rows.len();
                            (Body::Doc(Arc::new(doc)), language, n)
                        }
                        crate::git::Opened::TooBig => (Body::Note("Too big to show".into()), String::new(), 0),
                        crate::git::Opened::Binary => (Body::Note("Binary file".into()), String::new(), 0),
                        crate::git::Opened::Failed(e) => (Body::Note(format!("Can't read it: {e}")), String::new(), 0),
                    }
                })
                .await;
            let _ = this.update(cx, |me, cx| {
                if let Some(file) = me.open.iter_mut().find(|o| o.folder == folder && o.path == path) {
                    (file.body, file.language, file.lines) = loaded;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The open file again when it changed on disk (by what git says) or
    /// the look changed.
    fn refresh_open(&mut self, snap: Option<&Snapshot>, cx: &mut Context<Self>) {
        let look = theme::look();
        let Some(file) = self.open.get_mut(self.active) else { return };
        let sig = snap.map(|s| {
            let key = format!("{}{}", s.prefix, file.path);
            (s.staged.get(&key).copied().flatten(), s.unstaged.get(&key).copied().flatten())
        });
        let stale_look = matches!(&file.body, Body::Doc(d) if d.look != look);
        let first_sig = file.sig.is_none();
        let changed = !first_sig && sig.is_some() && file.sig != sig;
        if sig.is_some() {
            file.sig = sig;
        }
        if stale_look || changed {
            let (folder, path) = (file.folder.clone(), file.path.clone());
            if stale_look {
                file.body = Body::Loading;
            }
            self.load_file(folder, path, cx);
        }
    }

    /// Tabs, the code, and the footer.
    fn code_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = theme::pal();
        if self.open.is_empty() {
            return empty("No file open", "Pick a file on the left.");
        }
        self.active = self.active.min(self.open.len() - 1);
        let mut tabs = div().flex_none().h(px(34.)).flex().items_end().border_b_1().border_color(rgb(p.term_border)).overflow_hidden();
        for (i, f) in self.open.iter().enumerate() {
            let on = i == self.active;
            let name = f.path.rsplit('/').next().unwrap_or(&f.path).to_string();
            tabs = tabs.child(
                div()
                    .id(("file-tab", i))
                    .h_full()
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_none()
                    .border_b_2()
                    .border_color(rgb(if on { p.term_focus } else { p.term_bg }))
                    .when(on, |d| d.bg(rgb(p.term_panel)))
                    .text_color(rgb(if on { p.term_text } else { p.term_muted }))
                    .cursor_pointer()
                    .on_click(cx.listener(move |me, _, _, cx| {
                        me.active = i;
                        cx.notify();
                    }))
                    .child(name)
                    .child(
                        div()
                            .id(("file-tab-close", i))
                            .text_size(px(11.))
                            .text_color(rgb(p.term_muted))
                            .rounded(px(3.))
                            .px(px(3.))
                            .hover(|s| s.bg(rgb(p.term_line)))
                            .child("×")
                            .on_click(cx.listener(move |me, _, _, cx| {
                                cx.stop_propagation();
                                me.open.remove(i);
                                if me.active >= i && me.active > 0 {
                                    me.active -= 1;
                                }
                                cx.notify();
                            })),
                    ),
            );
        }
        let file = &self.open[self.active];
        let body: AnyElement = match &file.body {
            Body::Loading => div().into_any_element(),
            Body::Note(n) => empty(n.clone(), "").into_any_element(),
            Body::Doc(doc) => lines::view(("file", self.active), doc.clone(), &file.scroll).into_any_element(),
        };
        let editor_ok = self.can_open_editor(cx);
        let path = file.path.clone();
        let footer = div()
            .flex_none()
            .h(px(40.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(14.))
            .border_t_1()
            .border_color(rgb(p.term_border))
            .text_size(px(12.))
            .text_color(rgb(p.term_muted))
            .when(!file.language.is_empty(), |d| d.child(file.language.clone()))
            .when(file.lines > 0, |d| d.child(if file.lines == 1 { "1 line".to_string() } else { format!("{} lines", file.lines) }))
            .child("Read only")
            .child(div().flex_1())
            .child(button("open-editor", "Open in editor", editor_ok).when(editor_ok, |b| {
                b.on_click(cx.listener(move |me, _, _, cx| me.open_in_editor(&path, cx)))
            }));
        div().size_full().flex().flex_col().child(tabs).child(div().flex_1().min_h_0().child(body)).child(footer).into_any_element()
    }

    /// A desk has room for one more terminal.
    fn can_open_editor(&self, cx: &Context<Self>) -> bool {
        let hq = self.hq.read(cx);
        hq.selected
            .and_then(|d| hq.office.desks.get(d))
            .is_some_and(|d| d.terminals.len() < codes_hq_model::office::MAX_TERMINALS_PER_DESK)
            && hq.backend().is_some()
    }

    /// Open in editor: a terminal tab at the desk running `$EDITOR` (or nvim)
    /// on the file, in the same folder (D19's terminals).
    fn open_in_editor(&mut self, path: &str, cx: &mut Context<Self>) {
        let cmd = format!("${{EDITOR:-nvim}} {}", quote(path));
        self.hq.update(cx, |hq, cx| {
            let Some(desk) = hq.selected else { return };
            let worktree = hq.desk_agent(desk).and_then(|a| a.worktree.clone());
            hq.start_terminal(desk, Some(cmd), worktree, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Vec<String> {
        ["src/api/http.ts", "src/api/companies.ts", "src/types.ts", "README.md", ".env", "index.html", "src/ui/Button.tsx"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    #[test]
    fn closed_folders_hide_their_files() {
        let rows = tree_rows(&files(), &HashSet::new());
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["src", ".env", "index.html", "README.md"]);
        assert!(rows[0].dir && !rows[0].open);
    }

    #[test]
    fn open_folders_list_folders_first() {
        let open: HashSet<String> = ["src".into(), "src/api".into()].into();
        let rows = tree_rows(&files(), &open);
        let shown: Vec<(usize, &str)> = rows.iter().map(|r| (r.depth, r.name.as_str())).collect();
        assert_eq!(
            shown,
            [(0, "src"), (1, "api"), (2, "companies.ts"), (2, "http.ts"), (1, "ui"), (1, "types.ts"), (0, ".env"), (0, "index.html"), (0, "README.md")]
        );
        assert_eq!(rows[2].path, "src/api/companies.ts");
        assert_eq!(rows[4].path, "src/ui");
    }

    #[test]
    fn a_folder_not_read_yet_still_shows() {
        let rows = tree_rows(&["target/".to_string()], &HashSet::from(["target".to_string()]));
        assert_eq!(rows.len(), 1);
        assert!(rows[0].dir && rows[0].name == "target");
    }

    #[test]
    fn parents_and_quoting() {
        assert_eq!(parents("src/a/b.rs").collect::<Vec<_>>(), ["src", "src/a"]);
        assert_eq!(quote("it's.rs"), "'it'\\''s.rs'");
    }
}
