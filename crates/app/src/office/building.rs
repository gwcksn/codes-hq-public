//! The floors as a little building, top left of the office (D34): one
//! storey per floor, floor 1 at the bottom. Each storey has its name, a
//! window per desk (lit while an agent is there) and a lamp for the most
//! urgent agent. In pixel art the same building has square edges and
//! Jersey 10 text. A click on a storey shows that floor; the gear on the
//! roof opens Manage floors.

use super::{OfficeEvent, OfficeView};
use crate::theme::{self, FONT_UI};
use codes_hq_model::State;
use gpui::{AnyElement, Context, FontWeight, canvas, div, prelude::*, px, rgb};

/// The walls' width.
const WIDE: f32 = 196.;
const STOREY: f32 = 30.;
/// Jersey 10, like the pixel room's labels.
const PIXEL_FONT: &str = "Jersey 10";

impl OfficeView {
    pub(super) fn building(&self, pixel: bool, cx: &mut Context<Self>) -> AnyElement {
        let pal = theme::pal();
        let hq = self.hq.read(cx);
        let count = hq.floor_count();
        let shown = hq.floor.min(count - 1);
        // Pixel art: square corners, thicker edges, the pixel room's colours.
        let (wall, wall_open, edge, slab, line) = if pixel {
            (pal.px_wall, pal.px_wall_light, pal.px_skirting, pal.px_wall_light, pal.px_skirting)
        } else {
            (pal.wall_back, pal.trim, pal.trim_line, pal.trim, pal.trim_line)
        };
        let side = if pixel { 3. } else { 1. };
        let r = |v: f32| px(if pixel { 0. } else { v });

        let mut storeys = div().flex().flex_col().w(px(WIDE)).border_x(px(side)).border_color(rgb(edge));
        for f in (0..count).rev() {
            let on = f == shown;
            let name = hq.office.floors.get(f).map(|fl| fl.name.clone()).unwrap_or_else(|| format!("Floor {}", f + 1));
            // One window per desk: lit while an agent runs there.
            let lit: Vec<bool> = hq
                .floor_desks(f)
                .take(11)
                .map(|d| hq.office.desks[d].agents.iter().any(|a| hq.agent_state(&a.id) != State::NoSession))
                .collect();
            // The most urgent agent on the floor: needs you, done or working.
            let lamp = hq
                .floor_desks(f)
                .flat_map(|d| hq.office.desks[d].agents.iter().map(|a| hq.agent_state(&a.id)))
                .filter(|s| matches!(s, State::NeedsYou | State::Done | State::Working))
                .max_by_key(|s| s.urgency());
            let mut windows = div().flex_none().flex().gap(px(2.));
            for on_ in lit {
                windows = windows.child(
                    div()
                        .w(px(5.))
                        .h(px(7.))
                        .rounded(r(1.))
                        .bg(rgb(if on_ { theme::LAMP_LIGHT } else { line })),
                );
            }
            storeys = storeys
                .when(f + 1 < count, |s| s.child(div().h(px(2.)).bg(rgb(slab))))
                .child(
                    div()
                        .id(("floor", f))
                        .relative()
                        .h(px(STOREY))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .pl(px(12.))
                        .pr(px(9.))
                        .bg(rgb(if on { wall_open } else { wall }))
                        // The open floor: a lighter wall and a bar like a lit sign.
                        .when(on, |d| {
                            d.child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(rgb(theme::SELECTED)))
                        })
                        .when(!on, |d| d.hover(|s| s.bg(rgb(pal.card_hover))))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| this.hq.update(cx, |hq, cx| hq.show_floor(f, cx))))
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .map(|d| if pixel { d.font_family(PIXEL_FONT).text_size(px(18.)) } else { d.font_family(FONT_UI).font_weight(FontWeight::SEMIBOLD).text_size(px(12.)) })
                                .text_color(rgb(if on { pal.text } else { pal.muted }))
                                .child(name),
                        )
                        .child(windows.relative())
                        .child(
                            div()
                                .relative()
                                .flex_none()
                                .size(px(7.))
                                .rounded(r(4.))
                                .when_some(lamp, |d, s| d.bg(rgb(theme::state_dot(s)))),
                        ),
                );
        }

        let gear = div()
            .id("manage-floors")
            .absolute()
            .right(px(6.))
            .bottom(px(2.))
            .size(px(22.))
            .rounded(r(6.))
            .bg(rgb(pal.card))
            .border_1()
            .border_color(rgb(edge))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(pal.card_hover)))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(OfficeEvent::Floors)))
            .child(canvas(|_, _, _| {}, |b, _, window, _| crate::ui::gear(b, window, theme::pal().text)).size_full());
        // The roof: a slab a little wider than the walls, the gear on it.
        let roof = div()
            .relative()
            .w(px(WIDE + 8.))
            .h(px(28.))
            .child(gear)
            .child(div().absolute().bottom_0().left_0().right_0().h(px(6.)).rounded_t(r(3.)).bg(rgb(slab)).border_1().border_color(rgb(edge)));
        // A lobby with a door under floor 1, then the ground.
        let lobby = div()
            .w(px(WIDE))
            .h(px(14.))
            .border_x(px(side))
            .border_t(px(2.))
            .border_color(rgb(edge))
            .bg(rgb(wall))
            .flex()
            .justify_center()
            .items_end()
            .child(div().w(px(10.)).h(px(10.)).rounded_t(r(3.)).bg(rgb(slab)));
        let ground = div().w(px(WIDE + 16.)).h(px(4.)).rounded(r(2.)).bg(rgb(edge));

        div()
            .id("building")
            .when(!pixel, |d| d.absolute().left(px(20.)).top(px(4.)))
            .occlude()
            .flex()
            .flex_col()
            .items_center()
            .child(roof)
            .child(storeys)
            .child(lobby)
            .child(ground)
            .into_any_element()
    }
}
