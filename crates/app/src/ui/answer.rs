//! Answer from the office (E3, D37): Yes / No for an agent's permission
//! question, on the waiting line and from the rail's faces. A command is
//! always shown whole before Yes can be clicked.

use super::Root;
use crate::theme::{self, FONT_MONO, FONT_UI};
use codes_hq_model::Ask;
use gpui::{AnyElement, Context, Div, ElementId, FontWeight, MouseButton, SharedString, Stateful, div, prelude::*, px, rgb};

/// The bright button, as in the design (#FFA04D on ink).
const YES_BG: u32 = 0xFFA04D;

/// "Run npm test?" on the waiting line.
pub(super) fn line_question(ask: &Ask) -> String {
    let first = ask.full.lines().next().unwrap_or("");
    format!("{} {first}?", ask.verb)
}

/// The question over a whole command: "Run this command?".
pub(super) fn card_question(ask: &Ask) -> String {
    match ask.verb.as_str() {
        "Run" => "Run this command?".into(),
        "Edit" | "Write" => format!("{} this file?", ask.verb),
        "Fetch" => "Fetch this page?".into(),
        "Search for" => "Search for this?".into(),
        verb => format!("{verb}?"),
    }
}

fn yes_label(ask: &Ask, whole: bool) -> &'static str {
    if whole && ask.verb == "Run" { "Yes, run it" } else { "Yes" }
}

/// A small button in the terminal font; clicks stay on it.
fn button(id: impl Into<ElementId>, label: &'static str, bright: bool, h: f32) -> Stateful<Div> {
    let pal = theme::pal();
    div()
        .id(id.into())
        .flex_none()
        .h(px(h))
        .px(px(9.))
        .flex()
        .items_center()
        .rounded(px(5.))
        .border_1()
        .font_family(FONT_MONO)
        .text_size(px(12.))
        .cursor_pointer()
        .map(|b| {
            if bright {
                b.border_color(rgb(YES_BG)).bg(rgb(YES_BG)).text_color(rgb(theme::INK)).font_weight(FontWeight::BOLD)
            } else {
                b.border_color(rgb(pal.term_muted)).text_color(rgb(pal.term_text)).hover(|s| s.bg(gpui::Rgba { a: 0.10, ..rgb(pal.term_text) }))
            }
        })
        // Not the line's own click (open the desk), nor a window drag.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(label)
}

impl Root {
    /// Yes and No for `agent`'s question.
    fn yes_no(&self, agent: &str, ask: &Ask, whole: bool, h: f32, cx: &mut Context<Self>) -> Div {
        let (yes, no) = (agent.to_string(), agent.to_string());
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(button(SharedString::from(format!("yes-{agent}")), yes_label(ask, whole), true, h).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.answer(&yes, true, cx);
                },
            )))
            .child(button(SharedString::from(format!("no-{agent}")), "No", false, h).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.answer(&no, false, cx);
            })))
    }

    fn answer(&mut self, agent: &str, allow: bool, cx: &mut Context<Self>) {
        self.ask_open = None;
        self.ask_pop = None;
        self.hq.update(cx, |hq, cx| hq.answer(agent, allow, cx));
    }

    /// After the line's text: Yes / No for a short command, Show all for a
    /// long one (Yes only comes with the whole command), or Open.
    pub(super) fn line_buttons(&self, agent: &str, ask: Option<&Ask>, cx: &mut Context<Self>) -> Option<Div> {
        let ask = ask?;
        if ask.is_short() {
            return Some(self.yes_no(agent, ask, false, 22., cx));
        }
        if self.ask_open.as_deref() == Some(agent) {
            return None;
        }
        let id = agent.to_string();
        Some(div().flex_none().child(button(SharedString::from(format!("all-{agent}")), "Show all", false, 22.).on_click(cx.listener(
            move |this, _, _, cx| {
                cx.stop_propagation();
                this.ask_open = Some(id.clone());
                cx.notify();
            },
        ))))
    }

    /// Under the line of an opened long question: the whole command, then
    /// "Yes, run it" and No.
    pub(super) fn whole_card(&self, agent: &str, ask: &Ask, cx: &mut Context<Self>) -> Option<AnyElement> {
        if ask.is_short() || self.ask_open.as_deref() != Some(agent) {
            return None;
        }
        let pal = theme::pal();
        Some(
            div()
                .ml(px(28.))
                .mr(px(6.))
                .mt(px(4.))
                .mb(px(8.))
                .px(px(12.))
                .py(px(10.))
                .rounded(px(8.))
                .bg(rgb(pal.term_bg))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(div().font_family(FONT_MONO).text_size(px(12.)).line_height(px(19.)).text_color(rgb(pal.term_text)).child(ask.full.clone()))
                .child(self.yes_no(agent, ask, true, 22., cx))
                .into_any_element(),
        )
    }

    /// The rail's card for a waiting face with a question (E3Rail): who,
    /// the question, the whole command, Yes / No and Open desk. It opens
    /// `left` px right of the face (below it in the strip).
    pub(super) fn rail_card(&self, agent: &str, title: &str, ask: &Ask, stack: bool, left: f32, cx: &mut Context<Self>) -> AnyElement {
        let pal = theme::pal();
        let open = agent.to_string();
        let card = div()
            .absolute()
            .map(|d| if stack { d.top(px(44.)).left(px(0.)) } else { d.left(px(left)).bottom(px(0.)) })
            .w(px(320.))
            .p(px(14.))
            .rounded(px(12.))
            .border_1()
            .border_color(rgb(pal.term_border))
            .bg(rgb(pal.term_chrome))
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(10.))
            .font_family(FONT_UI)
            .text_size(px(13.))
            .text_color(rgb(pal.term_text))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.ask_pop = None;
                cx.notify();
            }))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(14.)).child(title.to_string()))
            .child(div().text_color(rgb(pal.term_muted)).child(card_question(ask)))
            .child(
                div()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(rgb(pal.term_bg))
                    .font_family(FONT_MONO)
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .child(ask.full.clone()),
            )
            .child(
                self.yes_no(agent, ask, true, 28., cx).w_full().child(
                    div()
                        .id(SharedString::from(format!("open-{agent}")))
                        .ml_auto()
                        .h(px(28.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(pal.term_panel)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.ask_pop = None;
                            this.open_agent(&open, window, cx);
                        }))
                        .child("Open desk"),
                ),
            );
        gpui::deferred(card).with_priority(1).into_any_element()
    }
}
