//! Settings › Agents (E6, D40): every account with its program and an
//! on/off switch, and a form to add one. Changes go to `config.toml`
//! through `Hq::set_account_enabled` and `Hq::add_account`, which keep the
//! file's comments. Environment variables and outfits stay hand edits.

use super::Root;
use super::settings::{panel, section};
use crate::theme::{self, FONT_MONO, FONT_UI};
use codes_hq_model::{Outfit, Program};
use gpui::{Context, Div, ElementId, FontWeight, KeyDownEvent, SharedString, Stateful, Window, div, prelude::*, px, rgb};

/// The Add an agent form.
#[derive(Clone, Debug)]
pub(super) struct AgentForm {
    program: Program,
    name: String,
    command: String,
    field: Field,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Name,
    Command,
}

impl AgentForm {
    fn new(program: Program) -> Self {
        Self { program, name: program.label().to_string(), command: program.default_command().to_string(), field: Field::Name }
    }

    fn text(&mut self) -> &mut String {
        match self.field {
            Field::Name => &mut self.name,
            Field::Command => &mut self.command,
        }
    }

    /// Picking another program swaps in its command, unless you typed one.
    fn set_program(&mut self, program: Program) {
        if self.command.trim().is_empty() || self.command == self.program.default_command() {
            self.command = program.default_command().to_string();
        }
        if self.name.trim().is_empty() || self.name == self.program.label() {
            self.name = program.label().to_string();
        }
        self.program = program;
    }
}

impl Root {
    fn open_agent_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.agent_form = Some(AgentForm::new(Program::Opencode));
        let f = self.agent_focus.clone();
        window.focus(&f, cx);
        cx.notify();
    }

    fn focus_agent_field(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.agent_form {
            form.field = field;
        }
        let f = self.agent_focus.clone();
        window.focus(&f, cx);
        cx.notify();
    }

    fn submit_agent_form(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.agent_form.take() else { return };
        // Errors (no name, program not found) come back in the notice bar.
        self.hq.update(cx, |hq, cx| hq.add_account(form.name.trim().to_string(), form.program, form.command, cx));
        cx.notify();
    }

    fn agent_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &mut self.agent_form else { return };
        let k = &ev.keystroke;
        let m = &k.modifiers;
        match k.key.as_str() {
            "enter" => return self.submit_agent_form(cx),
            // Esc closes the form; the next one closes Settings.
            "escape" => self.agent_form = None,
            "tab" => form.field = if form.field == Field::Name { Field::Command } else { Field::Name },
            "backspace" => {
                form.text().pop();
            }
            "v" if m.control => {
                if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    form.text().push_str(t.lines().next().unwrap_or_default());
                }
            }
            _ => match &k.key_char {
                Some(c) if !m.control && !m.alt && !m.platform && form.text().chars().count() < 80 => form.text().push_str(c),
                _ => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn agents_section(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let pal = theme::pal();
        let accounts: Vec<_> = {
            let hq = self.hq.read(cx);
            hq.config.accounts.iter().map(|(k, a)| (k.clone(), a.clone(), hq.config.outfit(k))).collect()
        };
        let mut list = panel();
        for (i, (key, a, outfit)) in accounts.into_iter().enumerate() {
            // The outfit's colour, as on the "Who should sit here?" cards.
            let swatch = div().flex_none().size(px(12.)).rounded_full().bg(rgb(if outfit == Outfit::Tie { 0xA98BFF } else { 0x2DC4CA }));
            let mark = (a.program == Program::Opencode).then(|| opencode_mark(12., pal.muted));
            let title = div()
                .flex()
                .items_center()
                .gap(px(6.))
                .children(mark)
                .child(div().font_family(FONT_UI).font_weight(FontWeight::SEMIBOLD).text_size(px(13.)).child(a.label.clone()))
                .child(div().font_family(FONT_MONO).text_size(px(11.)).text_color(rgb(pal.muted)).child(key.clone()));
            let note = format!("{} \u{b7} {}", a.program.label(), a.command.join(" "));
            let k = key.clone();
            let toggle = on_off(("agent-on", i).into(), a.enabled, cx, move |this, on, cx| {
                let key = k.clone();
                this.hq.update(cx, |hq, cx| hq.set_account_enabled(key, on, cx));
            });
            list = list.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(px(12.))
                    .gap_y(px(8.))
                    .py(px(12.))
                    .px(px(14.))
                    .when(i > 0, |d| d.border_t_1().border_color(rgb(pal.edge)))
                    .when(!a.enabled, |d| d.opacity(0.6))
                    .child(swatch)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(180.))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(title)
                            .child(div().font_family(FONT_UI).text_size(px(12.)).text_color(rgb(pal.muted)).child(note)),
                    )
                    .child(toggle),
            );
        }
        let bottom = match &self.agent_form {
            None => div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .py(px(12.))
                .px(px(14.))
                .border_t_1()
                .border_color(rgb(pal.edge))
                .child(
                    div()
                        .font_family(FONT_UI)
                        .text_size(px(12.))
                        .text_color(rgb(pal.muted))
                        .child("Off: not offered for new agents. Running ones keep going."),
                )
                .child(button("agent-add", "Add an agent", false, cx, |this, window, cx| this.open_agent_form(window, cx))),
            Some(form) => self.agent_form_view(form, window, cx),
        };
        section("Agents").child(list.child(bottom))
    }

    fn agent_form_view(&self, form: &AgentForm, window: &Window, cx: &mut Context<Self>) -> Div {
        let pal = theme::pal();
        let mut programs = div().flex_none().flex().gap(px(2.)).p(px(2.)).rounded(px(8.)).bg(rgb(pal.pill_bg));
        for (i, p) in Program::ALL.into_iter().enumerate() {
            let on = form.program == p;
            let mark = (p == Program::Opencode).then(|| opencode_mark(12., if on { pal.text } else { pal.muted }));
            programs = programs.child(
                pill_with(("agent-program", i).into(), p.label(), on, mark)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(f) = &mut this.agent_form {
                            f.set_program(p);
                        }
                        cx.notify();
                    })),
            );
        }
        let note = match form.program {
            Program::Claude => "Claude Code, with its hooks. For a second login, add CLAUDE_CONFIG_DIR as env in config.toml.",
            Program::Opencode => "OpenCode, with our plugin added for its states. Your own OpenCode config stays as it is.",
            Program::Other => "Any program. It can't report, so its desk shows only running or ended.",
        };
        let focused = self.agent_focus.is_focused(window);
        div()
            .track_focus(&self.agent_focus)
            .on_key_down(cx.listener(Self::agent_key))
            .flex()
            .flex_col()
            .gap(px(10.))
            .py(px(12.))
            .px(px(14.))
            .border_t_1()
            .border_color(rgb(pal.edge))
            .child(div().font_family(FONT_UI).font_weight(FontWeight::SEMIBOLD).text_size(px(13.)).child("Add an agent"))
            .child(programs)
            .child(div().font_family(FONT_UI).text_size(px(12.)).text_color(rgb(pal.muted)).child(note))
            .child(field_row("Name", self.agent_input(Field::Name, &form.name, "Work OpenCode", focused && form.field == Field::Name, cx)))
            .child(field_row("Command", self.agent_input(Field::Command, &form.command, "opencode", focused && form.field == Field::Command, cx)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(button("agent-cancel", "Cancel", false, cx, |this, _, cx| {
                        this.agent_form = None;
                        cx.notify();
                    }))
                    .child(button("agent-save", "Add", true, cx, |this, _, cx| this.submit_agent_form(cx))),
            )
    }

    /// A text field like Manage floors': what was typed with a caret.
    fn agent_input(&self, field: Field, text: &str, placeholder: &'static str, editing: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = theme::pal();
        let id: ElementId = match field {
            Field::Name => "agent-name".into(),
            Field::Command => "agent-command".into(),
        };
        let mono = field == Field::Command;
        div()
            .id(id)
            .flex_1()
            .h(px(28.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(if editing { p.pick } else { p.edge }))
            .bg(rgb(p.ground))
            .font_family(if mono { FONT_MONO } else { FONT_UI })
            .text_size(px(13.))
            .cursor_text()
            .on_click(cx.listener(move |this, _, window, cx| this.focus_agent_field(field, window, cx)))
            .when(text.is_empty(), |d| d.child(div().text_color(rgb(p.muted)).child(placeholder)))
            .when(!text.is_empty(), |d| d.child(div().text_color(rgb(p.text)).child(SharedString::from(text.to_string()))))
            .when(editing, |d| d.child(div().ml(px(1.)).w(px(1.5)).h(px(15.)).bg(rgb(p.text))))
    }
}

fn field_row(name: &'static str, input: Stateful<Div>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(div().w(px(72.)).flex_none().font_family(FONT_UI).text_size(px(12.)).text_color(rgb(theme::pal().muted)).child(name))
        .child(input)
}

/// One option in a row of pills, as in Settings' other choices.
fn pill(id: ElementId, text: &'static str, on: bool) -> Stateful<Div> {
    pill_with(id, text, on, None)
}

/// A pill with a small mark before its text.
fn pill_with(id: ElementId, text: &'static str, on: bool, mark: Option<Div>) -> Stateful<Div> {
    let pal = theme::pal();
    div()
        .id(id)
        .gap(px(6.))
        .min_w(px(36.))
        .h(px(26.))
        .px(px(10.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .when(on, |d| d.bg(rgb(pal.card)).shadow_sm())
        .font_family(FONT_UI)
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(12.))
        .text_color(rgb(if on { pal.text } else { pal.muted }))
        .cursor_pointer()
        .children(mark)
        .child(text)
}

/// OpenCode's mark: a tall block with a block cut out of it (its logo is
/// 10 by 12 with a 5 by 7.2 hole), drawn as a thick border so no picture
/// file or SVG loader is needed. `h` is its height in pixels.
pub(super) fn opencode_mark(h: f32, color: u32) -> Div {
    let side = h * 2.5 / 12.;
    let top = h * 2.4 / 12.;
    div()
        .flex_none()
        .w(px(h * 10. / 12.))
        .h(px(h))
        .border_color(rgb(color))
        .border_l(px(side))
        .border_r(px(side))
        .border_t(px(top))
        .border_b(px(top))
}

/// On / Off pills for one account.
fn on_off(id: ElementId, on: bool, cx: &mut Context<Root>, set: impl Fn(&mut Root, bool, &mut Context<Root>) + Clone + 'static) -> Div {
    let pal = theme::pal();
    let mut pills = div().flex_none().flex().gap(px(2.)).p(px(2.)).rounded(px(8.)).bg(rgb(pal.pill_bg));
    for (i, (text, value)) in [("On", true), ("Off", false)].into_iter().enumerate() {
        let set = set.clone();
        pills = pills.child(
            pill(ElementId::NamedChild(std::sync::Arc::new(id.clone()), SharedString::from(i.to_string())), text, on == value)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if on != value {
                        set(this, value, cx);
                    }
                })),
        );
    }
    pills
}

/// A small button: outlined, or filled for the main action.
fn button(
    id: &'static str,
    text: &'static str,
    main: bool,
    cx: &mut Context<Root>,
    click: impl Fn(&mut Root, &mut Window, &mut Context<Root>) + 'static,
) -> Stateful<Div> {
    let pal = theme::pal();
    div()
        .id(id)
        .flex_none()
        .h(px(30.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(if main { pal.pick } else { pal.edge_strong }))
        .bg(rgb(if main { pal.pick } else { pal.ground }))
        .font_family(FONT_UI)
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(13.))
        .text_color(rgb(if main { 0xFFFFFF } else { pal.text }))
        .cursor_pointer()
        .hover(|s| s.opacity(0.9))
        .on_click(cx.listener(move |this, _, window, cx| click(this, window, cx)))
        .child(text)
}
