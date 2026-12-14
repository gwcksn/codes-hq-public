//! The office folded to a list (D44), the step between the room and the
//! rail: every desk by name, its agents under it with their state, and the
//! desks grouped under their floor's name if you like, and who's waiting
//! at the bottom.

use super::rail::{desk_words, icon_button, side_tip, sidebar_icon};
use super::{Root, gear};
use crate::office::OfficeEvent;
use crate::theme::{self, FONT_MONO, FONT_UI};
use codes_hq_model::config::Motion;
use codes_hq_model::{Fold, State};
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, canvas, div, prelude::*, px, rgb};

/// The list's width.
const LIST: f32 = 240.;
/// The list's side padding.
const PAD: f32 = 8.;

/// The open-office sign: the sidebar's box without its bar.
fn office_icon(ink: u32) -> impl IntoElement {
    div().w(px(16.)).h(px(13.)).rounded(px(3.)).border(px(1.5)).border_color(rgb(ink))
}

impl Root {
    /// The folded office as a list: desks with their agents, then settings.
    pub(super) fn office_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let pal = theme::pal();
        let hq = self.hq.read(cx);
        let selected = hq.selected;
        let shown = hq.shown();
        let reduced = hq.config.motion == Motion::Reduced;
        let floors = hq.office.floors.len();
        let grouped = hq.office.settings.group_floors && floors > 1;
        let desks: Vec<_> = (0..hq.office.desks.len())
            .map(|i| (i, hq.office.desks[i].name(), hq.desk_state(i), hq.lamp(i), hq.floor_of(i), hq.desk_agents(i)))
            .collect();
        let floor_names: Vec<String> = hq.office.floors.iter().map(|f| f.name.clone()).collect();
        let group_on = hq.office.settings.group_floors;

        // Tooltips are off while a dialog is open (see `office_rail`).
        let tips = !(self.settings_open || self.floors_open || self.dress.is_some());
        let with_tip = move |title: SharedString, line: Option<String>, d: gpui::Stateful<Div>| {
            if tips { d.tooltip(side_tip(LIST, false, title, line)) } else { d }
        };

        let narrow = with_tip("Narrow to the rail".into(), None, icon_button("list-narrow"))
            .on_click(cx.listener(|this, _, window, cx| this.set_fold(Fold::Rail, window, cx)))
            .child(sidebar_icon(pal.term_muted));
        let open = with_tip("Show the office".into(), Some("Ctrl+Shift+O".into()), icon_button("list-open"))
            .on_click(cx.listener(|this, _, window, cx| this.set_fold(Fold::Open, window, cx)))
            .child(office_icon(pal.term_muted));
        let add = with_tip("Add project".into(), Some("Ctrl+Shift+A".into()), icon_button("list-add"))
            .text_size(px(18.))
            .on_click(cx.listener(|this, _, window, cx| this.open_add(window, cx)))
            .child("+");
        let top = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(PAD))
            .child(narrow)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl(px(6.))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(14.))
                    .text_color(rgb(pal.term_text))
                    .child("Codes HQ"),
            )
            .child(add)
            .child(open);

        // "Desks", and the floor grouping when there's more than one floor.
        let by_floor = (floors > 1).then(|| {
            with_tip(
                if group_on { "One list".into() } else { "Group by floor".into() },
                None,
                div()
                    .id("list-group-floors")
                    .flex_none()
                    .px(px(8.))
                    .h(px(22.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .text_size(px(11.))
                    .cursor_pointer()
                    .text_color(rgb(if group_on { pal.term_text } else { pal.term_muted }))
                    .when(group_on, |d| d.bg(rgb(pal.term_panel)))
                    .hover(move |s| s.bg(rgb(pal.term_panel)).text_color(rgb(pal.term_text))),
            )
            .on_click(cx.listener(|this, _, _, cx| this.hq.update(cx, |hq, cx| hq.toggle_group_floors(cx))))
            .child("By floor")
        });
        let heading = div()
            .flex_none()
            .flex()
            .items_center()
            .px(px(PAD + 8.))
            .h(px(24.))
            .child(div().flex_1().text_size(px(12.)).text_color(rgb(pal.term_muted)).child("Desks"))
            .children(by_floor);

        let mut list = div().id("list-desks").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap(px(2.)).px(px(PAD));
        let mut last_floor = None;
        for (i, name, state, lamp, floor, agents) in desks {
            if grouped && last_floor != Some(floor) {
                last_floor = Some(floor);
                list = list.child(
                    div()
                        .flex_none()
                        .px(px(8.))
                        .pt(px(if i == 0 { 2. } else { 10. }))
                        .pb(px(2.))
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(11.))
                        .text_color(rgb(pal.term_muted))
                        .child(floor_names.get(floor).cloned().unwrap_or_default()),
                );
            }
            let on = selected == Some(i);
            let row = div()
                .id(("list-desk", i))
                .flex_none()
                .h(px(30.))
                .px(px(8.))
                .rounded(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
                .text_size(px(13.))
                .text_color(rgb(if on { pal.term_text } else { pal.term_muted }))
                .when(on, |c| c.bg(rgb(pal.term_panel)).font_weight(FontWeight::SEMIBOLD))
                .when(!on, |c| c.hover(move |s| s.bg(rgb(pal.term_panel)).text_color(rgb(pal.term_text))))
                .map(|c| with_tip(name.clone().into(), desk_words(state, lamp), c))
                .on_click(cx.listener(move |this, _, window, cx| this.office_event(&OfficeEvent::Pick(i), window, cx)))
                .child(div().flex_none().w(px(18.)).font_family(FONT_MONO).text_size(px(12.)).child((i + 1).to_string()))
                .child(div().flex_1().min_w_0().truncate().child(name))
                .when_some(lamp, |c, l| c.child(div().flex_none().size(px(6.)).rounded(px(1.)).bg(rgb(l))))
                .when(state != State::NoSession, |c| {
                    c.child(div().flex_none().size(px(7.)).rounded_full().bg(rgb(theme::state_dot(state))))
                });
            list = list.child(row);

            // Its agents, a step in.
            for w in agents {
                let agent = w.agent.clone();
                let open_now = on && shown.contains(&w.agent);
                // A question the list can answer opens its card; anything else opens the agent (E3).
                let asks = w.ask.is_some();
                let card = w
                    .ask
                    .as_ref()
                    .filter(|_| self.ask_pop.as_deref() == Some(w.agent.as_str()))
                    .map(|ask| self.rail_card(&w.agent, &w.title, ask, false, LIST - PAD - 26. + 4., cx));
                let words = desk_words(w.state, None).unwrap_or_else(|| "not running".into());
                let face = self.ring_face(&w, 22., reduced, cx);
                list = list.child(
                    div()
                        .id(SharedString::from(format!("list-agent-{}", w.agent)))
                        .flex_none()
                        .relative()
                        .ml(px(26.))
                        .h(px(28.))
                        .px(px(6.))
                        .rounded(px(7.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(rgb(if open_now { pal.term_text } else { pal.term_muted }))
                        .when(open_now, |c| c.bg(rgb(pal.term_panel)))
                        .hover(move |s| s.bg(rgb(pal.term_panel)).text_color(rgb(pal.term_text)))
                        .when(card.is_none(), |c| with_tip(w.title.clone().into(), w.line.clone(), c))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if asks {
                                // Opens only: a click outside the card (this row too) closes it.
                                this.ask_pop = Some(agent.clone());
                                cx.notify();
                            } else {
                                this.open_agent(&agent, window, cx);
                            }
                        }))
                        .child(face)
                        .child(div().flex_1().min_w_0().truncate().child(w.label.clone()))
                        .child(div().flex_none().text_size(px(11.)).child(words))
                        .children(card),
                );
            }
        }

        let settings = with_tip("Settings".into(), Some("Ctrl+Shift+,".into()), icon_button("list-settings"))
            .on_click(cx.listener(|this, _, _, cx| this.set_settings(true, cx)))
            .child(canvas(|_, _, _| {}, |b, _, window, _| gear(b, window, theme::pal().term_muted)).size(px(22.)));

        div()
            .flex_none()
            .h_full()
            .w(px(LIST))
            .flex()
            .flex_col()
            .gap(px(6.))
            // Room above for macOS's window buttons, as in the rail.
            .pt(px(super::LIGHTS_BELOW))
            .pb(px(10.))
            .bg(rgb(pal.term_chrome))
            .border_r_1()
            .border_color(rgb(pal.term_border))
            .font_family(FONT_UI)
            .child(top)
            .child(div().flex_none().mx(px(PAD + 8.)).h(px(1.)).bg(rgb(pal.term_border)))
            .child(heading)
            .child(list)
            // Who's waiting stays in sight at the bottom, as under the room (D22).
            .child(self.waiting_bar(true, cx))
            .child(div().flex_none().px(px(PAD)).child(settings))
            .into_any_element()
    }
}
