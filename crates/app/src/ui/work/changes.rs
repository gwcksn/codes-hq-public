//! The Changes view (E1, SPEC §8b): commit box, Staged and Changes lists,
//! the picked file's diff.

use super::{Picked, WorkView, button, empty, letter_color, link, primary, split_path};
use crate::code::lines;
use crate::git::Snapshot;
use crate::theme::{self, FONT_MONO};
use codes_hq_model::git::{Entry, Kind};
use gpui::{AnyElement, Context, FontWeight, KeyDownEvent, Window, div, prelude::*, px, rgb};
use std::sync::Arc;

impl WorkView {
    pub(super) fn changes(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let hq = self.hq.read(cx);
        let Some((folder, _)) = hq.work_folder() else { return div().into_any_element() };
        if hq.git.get(&folder) == Some(&false) {
            return empty("Not a git repository", "Changes needs git. Files still works.");
        }
        let Some(snap) = hq.snaps.get(&folder).cloned() else { return empty("Reading changes…", "") };
        self.pick_default(&folder, &snap, cx);
        self.load_diff(&snap, cx);
        let top = self.commit_box(&folder, &snap, window, cx);
        let lists = self.lists(&folder, &snap, cx);
        let diff = self.diff_box(&snap);
        let p = theme::pal();
        let left = div().id("changes-left").flex().flex_col().gap(px(12.)).p(px(12.)).child(top).child(lists);
        if self.wide() {
            div()
                .size_full()
                .flex()
                .flex_row()
                .child(left.w(px(400.)).flex_none().h_full().overflow_y_scroll().track_scroll(&self.lists_scroll))
                .child(div().flex_1().min_w_0().h_full().py(px(12.)).pr(px(12.)).child(diff))
                .into_any_element()
        } else {
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(left.flex_none().max_h(gpui::relative(0.6)).overflow_y_scroll().track_scroll(&self.lists_scroll))
                .child(div().flex_1().min_h(px(120.)).px(px(12.)).pb(px(12.)).child(diff))
                .border_color(rgb(p.term_border))
                .into_any_element()
        }
    }

    /// With nothing picked, the first staged file, else the first changed one.
    fn pick_default(&mut self, folder: &std::path::Path, snap: &Snapshot, _: &mut Context<Self>) {
        let still_there = self.picked.as_ref().is_some_and(|p| {
            p.folder == folder
                && snap.status.entries.iter().any(|e| e.path == p.path && if p.staged { e.staged.is_some() } else { e.unstaged.is_some() })
        });
        if still_there {
            return;
        }
        let first = snap.status.staged().next().map(|e| (e, true)).or_else(|| snap.status.unstaged().next().map(|e| (e, false)));
        self.picked = first.map(|(e, staged)| Picked {
            folder: folder.to_path_buf(),
            path: e.path.clone(),
            staged,
            untracked: !staged && e.unstaged == Some(Kind::Untracked),
        });
    }

    /// The staged files whose secrets warning isn't answered yet.
    fn blocking(&self, folder: &std::path::Path, snap: &Snapshot) -> Vec<String> {
        snap.secrets.iter().filter(|s| !self.allowed.contains(&(folder.to_path_buf(), (*s).clone()))).cloned().collect()
    }

    /// Whether the open folder can be committed now, for the button and
    /// Ctrl+Enter alike.
    fn can_commit(&self, cx: &Context<Self>) -> bool {
        let hq = self.hq.read(cx);
        let Some((folder, _)) = hq.work_folder() else { return false };
        let Some(snap) = hq.snaps.get(&folder) else { return false };
        !hq.git_busy.contains_key(&folder)
            && snap.status.staged().next().is_some()
            && hq.drafts.get(&folder).is_some_and(|d| !d.trim().is_empty())
            && self.blocking(&folder, snap).is_empty()
    }

    /// Reads the picked file's diff in the background when it changed.
    fn load_diff(&mut self, snap: &Snapshot, cx: &mut Context<Self>) {
        let Some(p) = self.picked.clone() else {
            self.diff = None;
            return;
        };
        let version = snap.version(&p.path);
        let look = theme::look();
        let fresh = self.diff.as_ref().is_some_and(|(dp, dv, doc)| *dp == p && *dv == version && doc.look == look);
        if fresh || self.diff_loading.as_ref() == Some(&p) {
            return;
        }
        self.diff_loading = Some(p.clone());
        cx.spawn(async move |this, cx| {
            let q = p.clone();
            let doc = cx
                .background_executor()
                .spawn(async move { crate::git::file_diff(&q.folder, &q.path, q.staged, q.untracked).map(|d| lines::diff_doc(&q.path, &d, look)) })
                .await;
            let _ = this.update(cx, |me, cx| {
                if me.diff_loading.as_ref() == Some(&p) {
                    me.diff_loading = None;
                }
                if me.picked.as_ref() == Some(&p) {
                    match doc {
                        Ok(doc) => me.diff = Some((p, version, Arc::new(doc))),
                        Err(e) => me.hq.update(cx, |hq, _| hq.notice = Some(e)),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn commit_box(&mut self, folder: &std::path::Path, snap: &Snapshot, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = theme::pal();
        let hq = self.hq.read(cx);
        let busy = hq.git_busy.get(folder).copied();
        let draft = hq.drafts.get(folder).cloned().unwrap_or_default();
        let staged = snap.status.staged().count();
        let branch = snap.status.branch.clone().unwrap_or_else(|| "a detached HEAD".into());
        let focused = self.msg_focus.is_focused(window);
        let blocking = self.blocking(folder, snap);
        let can_commit = self.can_commit(cx);
        // It sends the staged diff to the account's AI, secrets and all.
        let can_generate = busy.is_none() && staged > 0 && blocking.is_empty();
        let ahead = snap.unpushed_count;
        let can_push = busy.is_none() && (ahead > 0 || (snap.status.upstream.is_none() && snap.status.branch.is_some()));

        let header = div()
            .flex()
            .items_center()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("Commit to {branch}")))
            .child(div().flex_1())
            .child(
                button("generate", if busy == Some("Writing…") { "Writing…" } else { "Generate message" }, can_generate)
                    .when(can_generate, |b| b.on_click(cx.listener(|me, _, _, cx| me.hq.update(cx, |hq, cx| hq.generate_message(cx))))),
            );

        // The message: typed here, Enter for a new line, Ctrl+Enter commits.
        let caret = || div().flex_none().w(px(7.)).h(px(15.)).bg(rgb(p.term_fg));
        let mut text = div().flex().flex_col();
        if draft.is_empty() {
            text = text.child(
                div()
                    .flex()
                    .when(focused, |d| d.child(caret()).child(div().w(px(6.))))
                    .child(div().text_color(rgb(p.term_muted)).child("What changed and why")),
            );
        } else {
            let lines: Vec<&str> = draft.split('\n').collect();
            let last = lines.len() - 1;
            for (i, line) in lines.into_iter().enumerate() {
                text = text.child(
                    div()
                        .flex()
                        .min_h(px(18.))
                        .child(div().child(line.to_string()))
                        .when(focused && i == last, |d| d.child(caret().ml(px(1.)))),
                );
            }
        }
        let field = div()
            .id("message")
            .track_focus(&self.msg_focus)
            .on_key_down(cx.listener(Self::message_key))
            .on_click(cx.listener(|me, _, window, cx| {
                let f = me.msg_focus.clone();
                window.focus(&f, cx);
                cx.notify();
            }))
            .min_h(px(90.))
            .max_h(px(200.))
            .overflow_y_scroll()
            .p(px(10.))
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(if focused { p.term_focus } else { p.term_border }))
            .bg(rgb(p.term_bg))
            .font_family(FONT_MONO)
            .text_size(px(13.))
            .text_color(rgb(p.term_fg))
            .cursor_text()
            .child(text);

        let secret = blocking.first().map(|name| {
            let (n, f) = (name.clone(), folder.to_path_buf());
            let (n2, f2) = (name.clone(), folder.to_path_buf());
            div()
                .p(px(12.))
                .rounded(px(6.))
                .bg(rgb(p.term_alert))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("{} looks like it holds secrets", split_path(name).0)))
                .child(div().text_size(px(13.)).child("Once it's pushed, changing the secrets is the only safe fix."))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(primary("unstage-secret", format!("Unstage {}", split_path(name).0), busy.is_none()).on_click(cx.listener(
                            move |me, _, _, cx| {
                                let paths = vec![n.clone()];
                                let _ = &f;
                                me.hq.update(cx, |hq, cx| hq.git_do("Unstaging…", move |dir| crate::git::unstage(dir, &paths), |_, _, _| {}, cx));
                            },
                        )))
                        .child(button("commit-anyway", "Commit anyway", true).on_click(cx.listener(move |me, _, _, cx| {
                            me.allowed.insert((f2.clone(), n2.clone()));
                            cx.notify();
                        }))),
                )
        });

        let commit_label = match busy {
            Some("Committing…") => "Committing…".to_string(),
            _ if staged == 1 => "Commit 1 file".into(),
            _ => format!("Commit {staged} files"),
        };
        let push_label = match busy {
            Some("Pushing…") => "Pushing…".to_string(),
            _ if ahead > 0 => format!("Push ↑{ahead}"),
            _ => "Push".into(),
        };
        let buttons = div()
            .flex()
            .gap(px(8.))
            .child(primary("commit", commit_label, can_commit).flex_1().when(can_commit, |b| b.on_click(cx.listener(|me, _, _, cx| me.commit(cx)))))
            .child(button("push", push_label, can_push).flex_1().when(can_push, |b| {
                b.on_click(cx.listener(|me, _, _, cx| {
                    me.hq.update(cx, |hq, cx| {
                        let Some((folder, _)) = hq.work_folder() else { return };
                        let upstream = hq.snaps.get(&folder).is_some_and(|s| s.status.upstream.is_some());
                        hq.git_do("Pushing…", move |dir| crate::git::push(dir, upstream), |_, _, _| {}, cx);
                    })
                }))
            }));

        div().flex().flex_col().gap(px(10.)).child(header).child(field).children(secret).child(buttons).into_any_element()
    }

    fn commit(&mut self, cx: &mut Context<Self>) {
        if !self.can_commit(cx) {
            return;
        }
        self.hq.update(cx, |hq, cx| {
            let Some((folder, _)) = hq.work_folder() else { return };
            let msg = hq.drafts.get(&folder).cloned().unwrap_or_default();
            let f = folder.clone();
            hq.git_do(
                "Committing…",
                move |dir| crate::git::commit(dir, msg.trim_end()),
                move |hq, ok, _| {
                    if ok {
                        hq.drafts.remove(&f);
                    }
                },
                cx,
            );
        });
        // "Commit anyway" only counts for the commit it was given for.
        self.allowed.clear();
    }

    fn message_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = &k.modifiers;
        let Some((folder, _)) = self.hq.read(cx).work_folder() else { return };
        let mut draft = self.hq.read(cx).drafts.get(&folder).cloned().unwrap_or_default();
        match k.key.as_str() {
            "enter" if m.control => {
                cx.stop_propagation();
                return self.commit(cx);
            }
            "enter" => draft.push('\n'),
            "escape" => {
                window.blur(cx);
                cx.stop_propagation();
                return cx.notify();
            }
            "backspace" if m.control => {
                let t = draft.trim_end_matches(|c: char| c.is_whitespace() && c != '\n');
                let cut = t.rfind(|c: char| c.is_whitespace()).map_or(0, |i| i + 1);
                draft.truncate(if cut == draft.len() { cut.saturating_sub(1) } else { cut });
            }
            "backspace" => {
                draft.pop();
            }
            "v" if m.control => {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    draft.push_str(&text.replace("\r\n", "\n"));
                }
            }
            _ => match &k.key_char {
                Some(c) if !m.control && !m.alt && !m.platform => draft.push_str(c),
                _ => return,
            },
        }
        self.hq.update(cx, |hq, _| {
            hq.drafts.insert(folder, draft);
        });
        cx.stop_propagation();
        cx.notify();
    }

    /// Staged and Changes, each with its "all" link.
    fn lists(&mut self, folder: &std::path::Path, snap: &Snapshot, cx: &mut Context<Self>) -> AnyElement {
        let p = theme::pal();
        let busy = self.hq.read(cx).git_busy.contains_key(folder);
        let staged: Vec<Entry> = snap.status.staged().cloned().collect();
        let changed: Vec<Entry> = snap.status.unstaged().cloned().collect();
        let mut col = div().flex().flex_col().gap(px(2.));
        let heading = |title: &'static str, n: usize| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .pt(px(8.))
                .pb(px(4.))
                .px(px(6.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().text_color(rgb(p.term_muted)).child(n.to_string()))
                .child(div().flex_1())
        };
        if !staged.is_empty() {
            let paths: Vec<String> = staged.iter().flat_map(|e| e.paths(true)).collect();
            col = col.child(heading("Staged", staged.len()).when(!busy, |h| {
                h.child(link("unstage-all", "Unstage all").on_click(cx.listener(move |me, _, _, cx| {
                    let paths = paths.clone();
                    me.hq.update(cx, |hq, cx| hq.git_do("Unstaging…", move |dir| crate::git::unstage(dir, &paths), |_, _, _| {}, cx));
                })))
            }));
            for (i, e) in staged.iter().enumerate() {
                col = col.child(self.file_row(("staged", i), folder, e, true, snap, busy, cx));
            }
        }
        if !changed.is_empty() {
            let paths: Vec<String> = changed.iter().flat_map(|e| e.paths(false)).collect();
            col = col.child(heading("Changes", changed.len()).when(!busy, |h| {
                h.child(link("stage-all", "Stage all").on_click(cx.listener(move |me, _, _, cx| {
                    let paths = paths.clone();
                    me.hq.update(cx, |hq, cx| hq.git_do("Staging…", move |dir| crate::git::stage(dir, &paths), |_, _, _| {}, cx));
                })))
            }));
            for (i, e) in changed.iter().enumerate() {
                col = col.child(self.file_row(("changed", i), folder, e, false, snap, busy, cx));
            }
        }
        if staged.is_empty() && changed.is_empty() {
            col = col.child(div().px(px(6.)).py(px(8.)).text_color(rgb(p.term_muted)).child("No changes. Everything is committed."));
        }
        if snap.unpushed_count > 0 {
            col = col.child(heading("Not pushed", snap.unpushed_count).when_some(snap.pushes_to.clone(), |h, to| {
                h.child(div().text_size(px(12.)).text_color(rgb(p.term_muted)).child(format!("to {to}")))
            }));
            for c in &snap.unpushed {
                let dim = || div().flex_none().text_size(px(12.)).text_color(rgb(p.term_muted));
                col = col.child(
                    div()
                        .h(px(26.))
                        .px(px(6.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(c.subject.clone()))
                        .child(dim().font_family(FONT_MONO).child(c.id.clone()))
                        .child(dim().child(c.age.clone())),
                );
            }
            let more = snap.unpushed_count.saturating_sub(snap.unpushed.len());
            if more > 0 {
                col = col.child(div().px(px(6.)).py(px(4.)).text_size(px(12.)).text_color(rgb(p.term_muted)).child(format!("and {more} more")));
            }
        }
        col.into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn file_row(
        &self,
        id: (&'static str, usize),
        folder: &std::path::Path,
        e: &Entry,
        staged: bool,
        snap: &Snapshot,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = theme::pal();
        let c = &p.code;
        let kind = if staged { e.staged } else { e.unstaged }.unwrap_or(Kind::Modified);
        // `None` when not counted, `Some(None)` for a binary file.
        let counted = if staged { &snap.staged } else { &snap.unstaged }.get(&e.path).copied();
        let counts = counted.flatten();
        let pick = Picked { folder: folder.to_path_buf(), path: e.path.clone(), staged, untracked: kind == Kind::Untracked };
        let on = self.picked.as_ref() == Some(&pick);
        let (name, dir) = split_path(&e.path);
        let paths = e.paths(staged);
        let toggle = div()
            .id((id.0, id.1 + 100_000))
            .w(px(20.))
            .flex_none()
            .flex()
            .justify_center()
            .text_size(px(15.))
            .text_color(rgb(p.term_text))
            .rounded(px(4.))
            .when(!busy, |d| d.cursor_pointer().hover(|s| s.bg(rgb(p.term_panel))))
            .child(if staged { "−" } else { "+" })
            .when(!busy, |d| {
                d.on_click(cx.listener(move |me, _, _, cx| {
                    cx.stop_propagation();
                    let paths = paths.clone();
                    me.hq.update(cx, |hq, cx| {
                        if staged {
                            hq.git_do("Unstaging…", move |dir| crate::git::unstage(dir, &paths), |_, _, _| {}, cx)
                        } else {
                            hq.git_do("Staging…", move |dir| crate::git::stage(dir, &paths), |_, _, _| {}, cx)
                        }
                    });
                }))
            });
        div()
            .id(id)
            .h(px(26.))
            .px(px(6.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(5.))
            .when(on, |d| d.bg(rgb(p.term_panel)))
            .when(!on, |d| d.hover(|s| s.bg(rgb(p.term_line))))
            .cursor_pointer()
            .on_click(cx.listener(move |me, _, _, cx| {
                me.picked = Some(pick.clone());
                cx.notify();
            }))
            .child(div().flex_none().whitespace_nowrap().child(name.to_string()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(12.))
                    .text_color(rgb(p.term_muted))
                    .child(dir.to_string()),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(6.))
                    .font_family(FONT_MONO)
                    .text_size(px(12.))
                    .when_some(counts, |d, (a, r)| {
                        d.when(a > 0, |d| d.child(div().text_color(rgb(c.add)).child(format!("+{a}"))))
                            .when(r > 0, |d| d.child(div().text_color(rgb(c.del)).child(format!("−{r}"))))
                    })
                    .when(counted == Some(None) && kind != Kind::Deleted, |d| d.child(div().text_color(rgb(p.term_muted)).child("bin"))),
            )
            .child(
                div()
                    .w(px(14.))
                    .flex_none()
                    .font_family(FONT_MONO)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(12.))
                    .text_color(rgb(letter_color(kind)))
                    .child(kind.letter()),
            )
            .child(toggle)
            .into_any_element()
    }

    /// The picked file's diff: its path, then the lines.
    fn diff_box(&self, snap: &Snapshot) -> AnyElement {
        let p = theme::pal();
        let frame = div().size_full().flex().flex_col().rounded(px(8.)).border_1().border_color(rgb(p.term_border)).overflow_hidden().bg(rgb(p.term_bg));
        let Some(picked) = &self.picked else {
            return frame.child(empty("Nothing to show", "Pick a file to see what changed.")).into_any_element();
        };
        let title = div()
            .flex_none()
            .h(px(32.))
            .px(px(12.))
            .flex()
            .items_center()
            .border_b_1()
            .border_color(rgb(p.term_border))
            .child(picked.path.clone());
        let body: AnyElement = match &self.diff {
            Some((dp, _, doc)) if dp == picked => {
                if doc.rows.is_empty() {
                    let counts = if picked.staged { &snap.staged } else { &snap.unstaged };
                    let binary = counts.get(&picked.path) == Some(&None);
                    empty(if binary { "Binary file" } else { "No changes to show" }, "").into_any_element()
                } else {
                    lines::view("diff", doc.clone(), &self.diff_scroll).into_any_element()
                }
            }
            _ => div().into_any_element(),
        };
        frame.child(title).child(div().flex_1().min_h_0().child(body)).into_any_element()
    }
}
