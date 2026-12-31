//! Changes (E1) and Files (E2): what an agent did, without leaving the
//! office (SPEC §8b, D28). One view for both; `Hq` keeps the git snapshots
//! and runs git, this keeps what is picked, open and typed.

mod changes;
mod files;

use crate::code::lines::Doc;
use crate::git::Version;
use crate::hq::{DeskView, Hq};
use crate::theme::{self, FONT_TERM_UI};
use gpui::{
    App, Bounds, Context, Div, ElementId, FocusHandle, Pixels, Render, ScrollHandle, Stateful, UniformListScrollHandle, Window, canvas, div,
    prelude::*, px, rgb,
};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

/// From this width, the diff sits beside the lists (E1Diff) and not under them.
const WIDE: f32 = 1000.;

/// A file picked in the Changes lists.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Picked {
    folder: PathBuf,
    path: String,
    staged: bool,
    untracked: bool,
}

/// A file open in Files.
struct OpenFile {
    folder: PathBuf,
    path: String,
    body: Body,
    language: String,
    lines: usize,
    scroll: UniformListScrollHandle,
    /// What git said about the file when it was read: a change reads it again.
    sig: Option<Option<Version>>,
}

enum Body {
    Loading,
    Doc(Arc<Doc>),
    Note(String),
}

pub struct WorkView {
    hq: gpui::Entity<Hq>,
    /// The panel's width last frame, for the narrow and wide layouts.
    width: Rc<Cell<f32>>,

    // Changes
    picked: Option<Picked>,
    /// The diff on screen, for what was picked in which version.
    diff: Option<(Picked, Option<Version>, Arc<Doc>)>,
    diff_loading: Option<Picked>,
    diff_scroll: UniformListScrollHandle,
    lists_scroll: ScrollHandle,
    msg_focus: FocusHandle,
    /// "Commit anyway" was picked for these staged files.
    allowed: HashSet<(PathBuf, String)>,

    // Files
    tree: Option<(PathBuf, Arc<Vec<String>>)>,
    tree_loading: Option<PathBuf>,
    /// The Show ignored switch, the ignored paths in the list (dimmed), and
    /// whether the list has to be read again for them.
    show_ignored: bool,
    ignored: Arc<HashSet<String>>,
    tree_stale: bool,
    expanded: HashSet<String>,
    rows: Arc<Vec<files::TreeRow>>,
    tree_scroll: UniformListScrollHandle,
    open: Vec<OpenFile>,
    active: usize,
    /// Each folder's open files, kept while another desk is open.
    kept: HashMap<PathBuf, (Vec<OpenFile>, usize, HashSet<String>)>,

    _observe: gpui::Subscription,
}

impl WorkView {
    pub fn new(hq: gpui::Entity<Hq>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&hq, |_, _, cx| cx.notify());
        Self {
            hq,
            width: Rc::new(Cell::new(0.)),
            picked: None,
            diff: None,
            diff_loading: None,
            diff_scroll: UniformListScrollHandle::new(),
            lists_scroll: ScrollHandle::new(),
            msg_focus: cx.focus_handle(),
            allowed: HashSet::new(),
            tree: None,
            tree_loading: None,
            show_ignored: false,
            ignored: Default::default(),
            tree_stale: false,
            expanded: HashSet::new(),
            rows: Arc::new(vec![]),
            tree_scroll: UniformListScrollHandle::new(),
            open: vec![],
            active: 0,
            kept: HashMap::new(),
            _observe: observe,
        }
    }

    fn wide(&self) -> bool {
        self.width.get() >= WIDE
    }

    /// Records the panel's width each frame; a change of layout redraws.
    fn measure(&self) -> impl IntoElement {
        let width = self.width.clone();
        canvas(
            move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
                let w: f32 = bounds.size.width.into();
                if (w >= WIDE) != (width.get() >= WIDE) {
                    window.refresh();
                }
                width.set(w);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }
}

impl Render for WorkView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = self.hq.read(cx).view;
        let body = match view {
            DeskView::Changes => self.changes(window, cx),
            DeskView::Files => self.files(window, cx),
            DeskView::Panes => div().into_any_element(),
        };
        div()
            .relative()
            .size_full()
            .bg(rgb(theme::pal().term_ground))
            .font_family(FONT_TERM_UI)
            .text_size(px(13.))
            .text_color(rgb(theme::pal().term_text))
            .child(self.measure())
            .child(body)
    }
}

/// A plain button on the terminal side ("Generate message", "Push").
fn button(id: impl Into<ElementId>, label: impl Into<gpui::SharedString>, enabled: bool) -> Stateful<Div> {
    button_shape(id, label, enabled).when(enabled, |b| b.hover(|s| s.bg(rgb(theme::pal().term_panel))))
}

/// A button without its hover look: GPUI allows only one per element.
fn button_shape(id: impl Into<ElementId>, label: impl Into<gpui::SharedString>, enabled: bool) -> Stateful<Div> {
    let p = theme::pal();
    div()
        .id(id.into())
        .flex_none()
        .h(px(30.))
        .px(px(12.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(p.term_border))
        .text_size(px(13.))
        .text_color(rgb(if enabled { p.term_text } else { p.term_muted }))
        .when(enabled, |b| b.cursor_pointer())
        .when(!enabled, |b| b.opacity(0.6))
        .child(label.into())
}

/// The filled button ("Commit 2 files").
fn primary(id: impl Into<ElementId>, label: impl Into<gpui::SharedString>, enabled: bool) -> Stateful<Div> {
    let p = theme::pal();
    button_shape(id, label, enabled)
        .border_color(rgb(p.term_focus))
        .bg(rgb(if enabled { p.term_focus } else { p.term_panel }))
        .text_color(rgb(if enabled { theme::ON_BRIGHT } else { p.term_muted }))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .when(enabled, |b| b.hover(|s| s.opacity(0.9)))
}

/// A text link on a list header ("Stage all").
fn link(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex_none()
        .text_size(px(12.))
        .text_color(rgb(theme::pal().term_focus))
        .cursor_pointer()
        .hover(|s| s.underline())
        .child(label)
}

/// The colour of a status letter.
fn letter_color(kind: codes_hq_model::git::Kind) -> u32 {
    use codes_hq_model::git::Kind;
    let c = &theme::pal().code;
    match kind {
        Kind::Added | Kind::Untracked => c.letter_added,
        Kind::Deleted | Kind::Conflict => c.letter_deleted,
        Kind::Modified | Kind::Renamed => c.letter_modified,
    }
}

/// `src/setup/CompanyForm.tsx` → ("CompanyForm.tsx", "src/setup").
fn split_path(path: &str) -> (&str, &str) {
    match path.rsplit_once('/') {
        Some((dir, name)) => (name, dir),
        None => (path, ""),
    }
}

/// A message in the middle of the view ("Not a git repository").
fn empty(title: impl Into<gpui::SharedString>, body: impl Into<gpui::SharedString>) -> gpui::AnyElement {
    let p = theme::pal();
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .px_8()
        .child(div().text_size(px(15.)).text_color(rgb(p.term_text)).child(title.into()))
        .child(div().text_size(px(13.)).text_color(rgb(p.term_muted)).child(body.into()))
        .into_any_element()
}
