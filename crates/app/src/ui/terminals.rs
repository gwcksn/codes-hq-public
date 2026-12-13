//! Plain terminals at a desk (D19): their tabs, their pane's title row and
//! "+ Terminal" (D43). The state lives in `Hq`; this only draws and forwards.

use super::Root;
use crate::hq::{LAMP_RUNNING, LAMP_STOPPED, Run};
use crate::theme::{self, FONT_MONO, FONT_TERM_UI};
use codes_hq_model::office::MAX_TERMINALS_PER_DESK;
use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, Stateful, Window, div, prelude::*, px, rgb,
};

/// A tab in herdr's style; `on` is the open one.
pub(super) fn tab_chip(id: ElementId, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(30.))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(10.))
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(if on { theme::pal().term_border } else { theme::pal().term_chrome }))
        .when(on, |t| t.bg(rgb(theme::pal().term_panel)))
        .when(!on, |t| t.hover(|s| s.bg(rgb(theme::pal().term_line))))
        .font_family(FONT_TERM_UI)
        .text_size(px(13.))
        .text_color(rgb(if on { theme::pal().term_text } else { theme::pal().term_muted }))
        .cursor_pointer()
}

/// The small square at the start of a pane's title row.
pub(super) fn badge(text: String, bg: u32) -> Div {
    div()
        .flex_none()
        .min_w(px(16.))
        .h(px(16.))
        .px(px(3.))
        .rounded(px(4.))
        .bg(rgb(bg))
        .flex()
        .items_center()
        .justify_center()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(10.))
        .text_color(rgb(theme::ON_BRIGHT))
        .child(text)
}

/// A pane's title row: badge, name, folder. Callers add the right side.
pub(super) fn pane_title(badge: Div, name: String, folder: String) -> Div {
    div()
        .flex_none()
        .h(px(30.))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(10.))
        .font_family(FONT_TERM_UI)
        .text_size(px(13.))
        .text_color(rgb(theme::pal().term_text))
        .child(badge)
        .child(div().flex_none().child(name))
        .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(rgb(theme::pal().term_muted)).child(folder))
}

/// The words and colour for a terminal's state. A shell that runs needs no
/// words: it's just there.
fn run_look(run: Option<Run>, command: bool) -> (Option<String>, u32) {
    match run {
        Some(Run::Running) if command => (Some("Running".into()), LAMP_RUNNING),
        Some(Run::Running) | None => (None, theme::pal().term_muted),
        Some(Run::Finished) => (Some("Finished".into()), theme::pal().term_muted),
        Some(Run::Stopped(Some(c))) => (Some(format!("Stopped · exit {c}")), LAMP_STOPPED),
        Some(Run::Stopped(None)) => (Some("Stopped".into()), LAMP_STOPPED),
    }
}

/// A small text button for the title row.
fn small_button(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex_none()
        .px(px(8.))
        .py(px(2.))
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(theme::pal().term_border))
        .text_size(px(12.))
        .text_color(rgb(theme::pal().term_text))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(theme::pal().term_panel)))
        .child(label)
}

impl Root {
    /// The terminal tabs after the agents', then "+ Terminal".
    pub(super) fn terminal_tabs(&self, mut strip: Div, desk: usize, cx: &mut Context<Self>) -> Div {
        let hq = self.hq.read(cx);
        let Some(d) = hq.office.desks.get(desk) else { return strip };
        let adding = hq.adding_agent || hq.on_work();
        for (t, slot) in d.terminals.iter().enumerate() {
            let on = !adding && hq.term == t && (hq.on_term || hq.split || d.agents.is_empty());
            // Claude started here by hand shows as Claude, with its state (D36).
            let claude = hq.claude_in(&slot.id);
            let (words, color) = run_look(hq.run_of(&slot.id), slot.command.is_some());
            let title = if claude.is_some() { "claude".to_string() } else { slot.title() };
            let id = slot.id.clone();
            strip = strip.child(
                tab_chip(("term", t).into(), on)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.hq.update(cx, |hq, cx| hq.select_term(desk, t, cx));
                        this.focus_terminal(window, cx);
                    }))
                    .child(div().font_family(FONT_MONO).text_size(px(12.)).text_color(rgb(theme::pal().term_muted)).child(">_"))
                    .child(div().max_w(px(160.)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(title))
                    .map(|c| match claude {
                        Some(state) => c
                            .child(div().text_color(rgb(theme::pal().term_muted)).child(theme::state_title(state)))
                            .child(div().size(px(8.)).rounded_full().bg(rgb(theme::state_dot(state)))),
                        None => c.when_some(words, |c, w| c.child(div().text_color(rgb(color)).child(w))),
                    })
                    .child(
                        div()
                            .id(("close-term", t))
                            .size(px(18.))
                            .rounded(px(4.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(theme::pal().term_muted))
                            .hover(|s| s.bg(rgb(theme::pal().term_border)).text_color(rgb(theme::pal().term_text)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.hq.update(cx, |hq, cx| hq.close_terminal(id.clone(), cx));
                                this.focus_terminal(window, cx);
                            }))
                            .child("×"),
                    ),
            );
        }
        if d.terminals.len() < MAX_TERMINALS_PER_DESK && !hq.is_missing(desk) {
            strip = strip.child(
                tab_chip("add-term".into(), false)
                    .on_click(cx.listener(|this, _, window, cx| this.open_shell(window, cx)))
                    .child(div().text_size(px(16.)).child("+"))
                    .child("Terminal"),
            );
        }
        strip
    }

    /// A terminal pane's title row: what it runs, where, how it's doing,
    /// and Run again / Close.
    pub(super) fn terminal_title(&self, id: &str, cx: &mut Context<Self>) -> AnyElement {
        let hq = self.hq.read(cx);
        let Some((d, t)) = hq.office.find_terminal(id) else { return div().into_any_element() };
        let desk = &hq.office.desks[d];
        let slot = &desk.terminals[t];
        let folder = slot.worktree.as_deref().map_or(desk.path.clone(), |w| crate::agents::worktree_dir(&desk.path, w));
        let run = hq.run_of(id);
        let claude = hq.claude_in(id);
        let (words, color) = match claude {
            Some(state) => (Some(theme::state_title(state).to_string()), theme::state_dot(state)),
            None => run_look(run, slot.command.is_some()),
        };
        let title = if claude.is_some() { "claude".to_string() } else { slot.title() };
        let ended = matches!(run, Some(Run::Finished | Run::Stopped(_)));
        let (again, close) = (id.to_string(), id.to_string());
        pane_title(badge(">_".into(), theme::pal().term_border), title, crate::add::tilde(&folder))
            .child(
                div()
                    .ml_auto()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .when_some(words, |r, w| {
                        r.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_color(rgb(theme::pal().term_muted))
                                .child(w)
                                .child(div().size(px(8.)).rounded_full().bg(rgb(color))),
                        )
                    })
                    .when(ended && slot.command.is_some(), |r| {
                        r.child(small_button("run-again", "Run again").on_click(cx.listener(move |this, _, _, cx| {
                            this.hq.update(cx, |hq, cx| hq.run_again(again.clone(), cx));
                        })))
                    })
                    .child(small_button("close-pane", "Close").on_click(cx.listener(move |this, _, window, cx| {
                        this.hq.update(cx, |hq, cx| hq.close_terminal(close.clone(), cx));
                        this.focus_terminal(window, cx);
                    }))),
            )
            .into_any_element()
    }

    /// "+ Terminal" (D43): opens your shell at once, from the tab strip or
    /// an empty desk (D24), in the open agent's own copy if it has one,
    /// else the desk folder (like Changes and Files, D28).
    pub(super) fn open_shell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hq.update(cx, |hq, cx| {
            let Some(desk) = hq.selected else { return };
            let worktree = hq.desk_agent(desk).and_then(|a| a.worktree.clone());
            hq.start_terminal(desk, None, worktree, cx);
        });
        self.focus_terminal(window, cx);
    }
}
