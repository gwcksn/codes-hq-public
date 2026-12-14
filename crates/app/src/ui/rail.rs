//! The office folded away (D21): a rail on the left, or a strip on top when
//! the terminal sits below. Desks on one end, who's waiting on the other, so
//! a hidden room still tells you what the agents are doing.

use super::{Root, Who, gear};
use crate::hq::{LAMP_STOPPED, Waiting};
use crate::office::OfficeEvent;
use crate::theme::{self, FONT_MONO, FONT_UI};
use codes_hq_model::{Fold, State};
use codes_hq_model::config::Motion;
use gpui::{
    Animation, AnimationExt, AnyElement, AnyView, App, Context, Div, FontWeight, SharedString, Window, canvas, div,
    pulsating_between, prelude::*, px, rgb,
};
use std::time::Duration;

/// The rail's width, or the strip's height.
pub(super) const RAIL: f32 = 56.;
const STRIP: f32 = 44.;
/// Faces in the waiting part, most urgent first.
const FACES: usize = 6;

/// A hover label: the project name, or what a waiting agent wants. The last
/// two say which way to step out of the rail, and how far.
struct Tip(SharedString, Option<SharedString>, bool, gpui::Pixels);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let pal = theme::pal();
        let label = div()
            .max_w(px(320.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(8.))
            .bg(rgb(pal.term_panel))
            .border_1()
            .border_color(rgb(pal.term_border))
            .font_family(FONT_UI)
            .text_size(px(13.))
            .text_color(rgb(pal.term_text))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(self.0.clone()))
            .when_some(self.1.clone(), |d, l| d.child(div().text_size(px(12.)).text_color(rgb(pal.term_muted)).child(l)));
        // Transparent padding: the label itself starts past the rail.
        div().map(|d| if self.2 { d.pt(self.3) } else { d.pl(self.3) }).child(label)
    }
}

/// Builds a hover label for the rail. GPUI puts a tooltip just under the
/// mouse, where it would cover the next desk, so the label pads itself out
/// past the rail's edge (right of the rail, or below the strip). GPUI builds
/// it at the moment it records the mouse position, so the gap is exact.
fn tip(stack: bool, title: impl Into<SharedString>, line: Option<String>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    side_tip(if stack { STRIP } else { RAIL }, stack, title, line)
}

/// A hover label that starts past a side bar `edge` wide (or tall, with `below`).
pub(super) fn side_tip(
    edge: f32,
    below: bool,
    title: impl Into<SharedString>,
    line: Option<String>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let (title, line) = (title.into(), line.map(SharedString::from));
    move |window, cx| {
        let m = window.mouse_position();
        let pad = if below { px(edge + 4.) - m.y } else { px(edge + 6.) - m.x }.max(px(0.));
        cx.new(|_| Tip(title.clone(), line.clone(), below, pad)).into()
    }
}

/// A square icon button in the rail.
pub(super) fn icon_button(id: &'static str) -> gpui::Stateful<Div> {
    let pal = theme::pal();
    div()
        .id(id)
        .flex_none()
        .size(px(32.))
        .rounded(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(rgb(pal.term_muted))
        .hover(move |s| s.bg(rgb(pal.term_panel)).text_color(rgb(pal.term_text)))
}

/// The sidebar sign: a rounded box with a bar on its left. `ink` is its colour.
pub(super) fn sidebar_icon(ink: u32) -> impl IntoElement {
    div()
        .w(px(16.))
        .h(px(13.))
        .rounded(px(3.))
        .border(px(1.5))
        .border_color(rgb(ink))
        .flex()
        .child(div().w(px(4.5)).h_full().border_r(px(1.5)).border_color(rgb(ink)))
}

impl Root {
    /// The folded office: desks, then who's waiting, then settings.
    pub(super) fn office_rail(&self, stack: bool, cx: &mut Context<Self>) -> AnyElement {
        let pal = theme::pal();
        let hq = self.hq.read(cx);
        let selected = hq.selected;
        let desks: Vec<(usize, String, State, Option<u32>)> =
            hq.office.desks.iter().enumerate().map(|(i, d)| (i, d.name(), hq.desk_state(i), hq.lamp(i))).collect();
        // With more than one floor, each floor's desks sit under its name (E11Rail).
        let floor_starts: Vec<(usize, String)> = if hq.office.floors.len() > 1 {
            hq.office.floors.iter().enumerate().filter_map(|(f, fl)| {
                let r = hq.office.floor_range(f);
                (!r.is_empty()).then(|| (r.start, fl.name.clone()))
            }).collect()
        } else {
            vec![]
        };
        let waiting = hq.waiting(FACES);
        let reduced = hq.config.motion == Motion::Reduced;
        // GPUI keeps a shown tooltip until the mouse moves, even under a
        // dialog's backdrop. Leaving the tooltips off while one is open
        // makes GPUI drop it at once.
        let tips = !(self.settings_open || self.floors_open || self.dress.is_some());
        let with_tip = move |title: SharedString, line: Option<String>, d: gpui::Stateful<Div>| {
            if tips { d.tooltip(tip(stack, title, line)) } else { d }
        };

        // The rail widens to the list (D44); the strip has no list, so it opens the office.
        let (wider, label) = if stack { (Fold::Open, "Show the office") } else { (Fold::List, "Show the list") };
        let expand = with_tip(label.into(), stack.then(|| "Ctrl+Shift+O".into()), icon_button("expand-office"))
            .on_click(cx.listener(move |this, _, window, cx| this.set_fold(wider, window, cx)))
            .child(sidebar_icon(pal.term_muted));
        let add = with_tip("Add project".into(), None, icon_button("rail-add"))
            .text_size(px(18.))
            .on_click(cx.listener(|this, _, window, cx| this.open_add(window, cx)))
            .child("+");

        // Desks: number, state dot, lamp.
        let mut list = div().id("rail-desks").flex().gap(px(4.)).map(|d| {
            if stack { d.flex_row().items_center().overflow_x_scroll() } else { d.flex_col().items_center().overflow_y_scroll() }
        });
        for (i, name, state, lamp) in desks {
            if let Some((_, floor)) = floor_starts.iter().find(|(start, _)| *start == i) {
                list = list.child(
                    div()
                        .flex_none()
                        .max_w(px(if stack { 90. } else { 48. }))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .font_family(theme::FONT_TERM_UI)
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(10.))
                        .text_color(rgb(pal.term_muted))
                        .map(|d| if stack { d.pl(px(6.)) } else { d.pt(px(if i == 0 { 0. } else { 6. })) })
                        .child(floor.clone()),
                );
            }
            let on = selected == Some(i);
            let chip = div()
                .id(("rail-desk", i))
                .flex_none()
                .relative()
                .w(px(38.))
                .h(px(30.))
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .font_family(FONT_MONO)
                .text_size(px(13.))
                .text_color(rgb(if on { pal.term_text } else { pal.term_muted }))
                .when(on, |c| c.bg(rgb(pal.term_panel)).font_weight(FontWeight::SEMIBOLD))
                .when(!on, |c| c.hover(move |s| s.bg(rgb(pal.term_panel)).text_color(rgb(pal.term_text))))
                .cursor_pointer()
                .map(|c| with_tip(name.into(), desk_words(state, lamp), c))
                .on_click(cx.listener(move |this, _, window, cx| this.office_event(&OfficeEvent::Pick(i), window, cx)))
                .child((i + 1).to_string())
                .when(state != State::NoSession, |c| {
                    c.child(div().absolute().right(px(4.)).top(px(5.)).size(px(7.)).rounded_full().bg(rgb(theme::state_dot(state))))
                })
                .when_some(lamp, |c, l| c.child(div().absolute().right(px(5.)).bottom(px(5.)).size(px(5.)).rounded(px(1.)).bg(rgb(l))));
            list = list.child(chip);
        }

        // Who's waiting: faces with a ring in the card's colour.
        let mut faces = div().flex().items_center().gap(px(8.)).map(|d| if stack { d.flex_row() } else { d.flex_col() });
        if waiting.is_empty() {
            faces = faces.child(
                div()
                    .id("rail-nobody")
                    .size(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(pal.term_muted))
                    .map(|c| with_tip("Nobody is waiting for you".into(), None, c))
                    .child("·"),
            );
        }
        for w in waiting {
            let agent = w.agent.clone();
            // A question the office can answer opens its card; anything else opens the desk (E3).
            let asks = w.ask.is_some();
            let card = w.ask.as_ref().filter(|_| self.ask_pop.as_deref() == Some(w.agent.as_str())).map(|ask| self.rail_card(&w.agent, &w.title, ask, stack, 44., cx));
            faces = faces.child(
                div()
                    .id(SharedString::from(format!("rail-wait-{}", w.agent)))
                    .flex_none()
                    .relative()
                    .size(px(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(self.ring_face(&w, 36., reduced, cx))
                    .when(card.is_none(), |c| with_tip(w.title.clone().into(), w.line.clone(), c))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if asks {
                            // Opens only: a click outside the card (this face too) closes it.
                            this.ask_pop = Some(agent.clone());
                            cx.notify();
                        } else {
                            this.open_agent(&agent, window, cx);
                        }
                    }))
                    .children(card),
            );
        }

        let settings = with_tip("Settings".into(), None, icon_button("rail-settings"))
            .on_click(cx.listener(|this, _, _, cx| this.set_settings(true, cx)))
            .child(canvas(|_, _, _| {}, |b, _, window, _| gear(b, window, theme::pal().term_muted)).size(px(22.)));

        let rule = div().flex_none().bg(rgb(pal.term_border)).map(|d| if stack { d.w(px(1.)).h(px(24.)) } else { d.h(px(1.)).w(px(28.)) });
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .bg(rgb(pal.term_chrome))
            .map(|d| {
                if stack && super::MAC {
                    // Room for macOS's window buttons, on its left and level with them.
                    d.w_full().h(px(super::LIGHTS_MIDDLE * 2.)).flex_row().pl(px(super::LIGHTS_ROOM)).pr(px(8.)).border_b_1()
                } else if stack {
                    d.w_full().h(px(STRIP)).flex_row().px(px(8.)).border_b_1()
                } else {
                    d.h_full().w(px(RAIL)).flex_col().pt(px(super::LIGHTS_BELOW)).pb(px(10.)).border_r_1()
                }
            })
            .border_color(rgb(pal.term_border))
            .child(expand)
            .child(add)
            .child(rule)
            .child(div().flex_1().min_w_0().min_h_0().flex().map(|d| if stack { d.items_center() } else { d.justify_center() }).child(list))
            .child(faces)
            .child(settings)
            .into_any_element()
    }

    /// A waiting agent's face (or a stopped command's `>_`) in a ring of
    /// its state's colour; needs you pulses. `size` is the ring's outside.
    pub(super) fn ring_face(&self, w: &Waiting, size: f32, reduced: bool, cx: &mut Context<Self>) -> AnyElement {
        let pal = theme::pal();
        let ring = if w.terminal { LAMP_STOPPED } else { theme::state_dot(w.state) };
        let inner = size - 8.;
        let face = if w.terminal {
            div()
                .size(px(inner))
                .rounded(px(inner / 4.))
                .bg(rgb(pal.term_ground))
                .flex()
                .items_center()
                .justify_center()
                .font_family(FONT_MONO)
                .text_size(px((inner * 0.4).round()))
                .text_color(rgb(LAMP_STOPPED))
                .child(">_")
        } else {
            self.character(Who(w.avatar, w.outfit, theme::state_mood(w.state), w.accent), inner, None, cx)
        };
        let ring_el = div().absolute().inset_0().rounded(px(size * 0.28)).border_2().border_color(rgb(ring));
        let ring_el = if w.state == State::NeedsYou && !w.terminal && !reduced {
            ring_el
                .with_animation(
                    SharedString::from(format!("pulse-{}-{size}", w.agent)),
                    Animation::new(Duration::from_millis(1400)).repeat().with_easing(pulsating_between(0.35, 1.)),
                    |d, t| d.opacity(t),
                )
                .into_any_element()
        } else {
            ring_el.into_any_element()
        };
        div()
            .flex_none()
            .relative()
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            .child(face)
            .child(ring_el)
            .into_any_element()
    }

    /// The header's sidebar button and Ctrl+Shift+O: fold the open office
    /// into the list (the strip in a narrow window), or open it from either
    /// fold (D21, D44).
    pub(super) fn toggle_office(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fold = match self.hq.read(cx).office.settings.office_fold {
            Fold::Open if super::stacked(window) => Fold::Rail,
            Fold::Open => Fold::List,
            _ => Fold::Open,
        };
        self.set_fold(fold, window, cx);
    }

    /// Open the office or fold it (D21, D44). The room's clock stops while folded.
    pub(super) fn set_fold(&mut self, fold: Fold, window: &mut Window, cx: &mut Context<Self>) {
        self.hq.update(cx, |hq, cx| hq.set_fold(fold, cx));
        // Still stopped if Settings or Floors covers the office.
        self.sync_office_visible(cx);
        self.focus_terminal(window, cx);
    }
}

/// The tooltip line under a desk's name.
pub(super) fn desk_words(state: State, lamp: Option<u32>) -> Option<String> {
    let agents = match state {
        State::NoSession => None,
        State::Idle => Some("idle"),
        State::Working => Some("working"),
        State::NeedsYou => Some("needs you"),
        State::Done => Some("done"),
    };
    let lamp = lamp.map(|l| if l == LAMP_STOPPED { "a command stopped" } else { "a command is running" });
    match (agents, lamp) {
        (None, None) => None,
        (Some(a), None) => Some(a.to_string()),
        (None, Some(l)) => Some(l.to_string()),
        (Some(a), Some(l)) => Some(format!("{a} · {l}")),
    }
}
