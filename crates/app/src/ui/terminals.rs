//! Plain terminals at a desk (D19): their tabs, their pane's title row and
//! "New terminal". The state lives in `Hq`; this only draws and forwards.

use super::Root;
use crate::hq::{LAMP_RUNNING, LAMP_STOPPED, Run};
use crate::theme::{self, FONT_MONO, FONT_TERM_UI};
use codes_hq_model::office::MAX_TERMINALS_PER_DESK;
use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, KeyDownEvent, SharedString, Stateful, Window, div, prelude::*, px, rgb,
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
        let adding = hq.adding_agent || hq.adding_term || hq.on_work();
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
                tab_chip("add-term".into(), hq.adding_term)
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_new_terminal(window, cx)))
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

    /// "New terminal at …": where (when an agent has its own copy) and
    /// what to run. Empty runs your shell.
    pub(super) fn new_terminal(&self, desk: usize, cx: &mut Context<Self>) -> AnyElement {
        let hq = self.hq.read(cx);
        let Some(d) = hq.office.desks.get(desk) else { return div().into_any_element() };
        let copies: Vec<(usize, String)> =
            d.agents.iter().enumerate().filter_map(|(m, a)| Some((m, a.worktree.clone()?))).collect();
        let term_in = hq.term_in.clone();
        // Opening the form puts the keys here (focus_terminal).
        let focused = true;
        let place = |id: ElementId, on: bool, label: String| {
            tab_chip(id, on).border_color(rgb(if on { theme::pal().term_focus } else { theme::pal().term_border })).child(label)
        };
        let mut wheres = div().flex().flex_wrap().gap(px(6.)).child(
            place("in-main".into(), term_in.is_none(), format!("Main folder · {}", d.name())).on_click(cx.listener(
                |this, _, window, cx| {
                    this.hq.update(cx, |hq, cx| hq.set_term_in(None, cx));
                    this.focus_terminal(window, cx);
                },
            )),
        );
        for (m, w) in copies.iter().cloned() {
            let on = term_in.as_deref() == Some(w.as_str());
            wheres = wheres.child(place(("in-copy", m).into(), on, format!("Agent {}'s own copy", m + 1)).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.hq.update(cx, |hq, cx| hq.set_term_in(Some(w.clone()), cx));
                    this.focus_terminal(window, cx);
                },
            )));
        }
        let text: SharedString = if self.cmd.is_empty() {
            "Your shell. Or type a command, like flutter run".into()
        } else {
            self.cmd.clone().into()
        };
        let field = div()
            .id("command")
            .track_focus(&self.cmd_focus)
            .on_key_down(cx.listener(Self::command_key))
            .on_click(cx.listener(|this, _, window, cx| {
                let f = this.cmd_focus.clone();
                window.focus(&f, cx);
            }))
            .h(px(36.))
            .px_3()
            .flex()
            .items_center()
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(if focused { theme::pal().term_focus } else { theme::pal().term_border }))
            .bg(rgb(theme::pal().term_bg))
            .font_family(FONT_MONO)
            .text_size(px(13.))
            .cursor_text();
        // The caret sits where the next letter goes: before the placeholder
        // while the field is empty, after the command once there is one.
        let caret = |gap: gpui::Pixels| div().flex_none().w(px(7.)).h(px(15.)).ml(gap).bg(rgb(theme::pal().term_fg));
        let field = if self.cmd.is_empty() {
            field
                .when(focused, |f| f.child(caret(px(0.))).child(div().w(px(6.))))
                .child(div().text_color(rgb(theme::pal().term_muted)).child(text))
        } else {
            field.child(div().text_color(rgb(theme::pal().term_fg)).child(text)).when(focused, |f| f.child(caret(px(1.))))
        };
        let label = |t: &'static str| div().text_size(px(12.)).text_color(rgb(theme::pal().term_muted)).child(t);
        div()
            .size_full()
            .p_5()
            .flex()
            .flex_col()
            .gap(px(14.))
            .bg(rgb(theme::pal().term_ground))
            .font_family(FONT_TERM_UI)
            .text_size(px(13.))
            .text_color(rgb(theme::pal().term_text))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(format!("New terminal at {}", d.name())))
                    .child(
                        div()
                            .text_color(rgb(theme::pal().term_muted))
                            .child("It keeps running when you close Codes HQ. Close it from its tab."),
                    ),
            )
            .when(!copies.is_empty(), |c| c.child(div().flex().flex_col().gap(px(6.)).child(label("Where")).child(wheres)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(label("Run"))
                    .child(field)
                    .child(label("A command lights a lamp on the desk: green while it runs, red if it stops.")),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        tab_chip("open-term".into(), true)
                            .bg(rgb(theme::pal().term_focus))
                            .border_color(rgb(theme::pal().term_focus))
                            .text_color(rgb(theme::pal().term_chrome))
                            .font_weight(FontWeight::SEMIBOLD)
                            .on_click(cx.listener(move |this, _, window, cx| this.open_new_terminal(desk, window, cx)))
                            .child("Open"),
                    )
                    .child(tab_chip("cancel-term".into(), false).border_color(rgb(theme::pal().term_border)).on_click(cx.listener(
                        |this, _, window, cx| {
                            this.hq.update(cx, |hq, cx| hq.toggle_adding_term(cx));
                            this.focus_terminal(window, cx);
                        },
                    )).child("Cancel")),
            )
            .into_any_element()
    }

    fn open_new_terminal(&mut self, desk: usize, window: &mut Window, cx: &mut Context<Self>) {
        let command = std::mem::take(&mut self.cmd);
        self.hq.update(cx, |hq, cx| {
            let place = hq.term_in.clone();
            hq.start_terminal(desk, Some(command), place, cx);
        });
        self.focus_terminal(window, cx);
    }

    /// "+ Terminal": opens the New terminal form with an empty field, or
    /// closes it. From the tab strip, or from an empty desk (D24).
    pub(super) fn toggle_new_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cmd.clear();
        self.hq.update(cx, |hq, cx| hq.toggle_adding_term(cx));
        self.focus_terminal(window, cx);
    }

    /// Typing in the command field: a single line, Enter opens, Esc cancels.
    fn command_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = &k.modifiers;
        match k.key.as_str() {
            "enter" => {
                if let Some(desk) = self.hq.read(cx).selected {
                    self.open_new_terminal(desk, window, cx);
                }
            }
            "escape" => {
                self.hq.update(cx, |hq, cx| hq.toggle_adding_term(cx));
                self.focus_terminal(window, cx);
            }
            "backspace" => {
                self.cmd.pop();
            }
            "v" if m.control => {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    self.cmd.push_str(text.lines().next().unwrap_or_default());
                }
            }
            _ => match &k.key_char {
                Some(c) if !m.control && !m.alt && !m.platform => self.cmd.push_str(c),
                _ => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }
}
