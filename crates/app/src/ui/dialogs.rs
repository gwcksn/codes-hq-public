//! Change avatar (SPEC §12), the shared dialog card, and the one way every
//! panel draws a character, in 3D or pixel art to match the office.
//!
//! This is a child module of `ui`, so it can use `Root`'s private fields.

use super::Root;
use crate::theme::{self, FONT_TITLE, FONT_UI};
use codes_hq_model::office::{Avatar, Style};
use codes_hq_model::Outfit;
use gpui::{
    AnyElement, Bounds, Context, Corners, Div, FontWeight, MouseButton, SharedString, canvas, div, point,
    prelude::*, px, rgb, size,
};


fn avatar_title(a: Avatar) -> &'static str {
    match a {
        Avatar::Robot => "Robot",
        Avatar::Cat => "Ginger cat",
        Avatar::Owl => "Pink owl",
        Avatar::Opencode => "Grey raccoon",
        Avatar::Chick => "Rooster chick",
    }
}

/// Who to draw: avatar, account, mood and accent.
pub(super) struct Who<'a>(pub &'static str, pub &'a str, pub &'a str, pub u32);

impl Root {
    /// A character `w` wide, as the prototype's `Agent` (box `w` × 1.08 w,
    /// cropped) or `PixelAgent` (28 × 34 art pixels, enlarged by a whole
    /// number so it stays sharp). Follows the office style unless `style` is given.
    pub(super) fn character(&self, who: Who, w: f32, style: Option<Style>, cx: &mut Context<Self>) -> Div {
        let Who(avatar, account, mood, accent) = who;
        let pixel = style.unwrap_or(self.hq.read(cx).office.settings.style) == Style::Pixel;
        let sf = self.scale_factor;
        if pixel {
            // Whole device pixels per art pixel; small faces still get 2×.
            let n = ((w * sf / 28.).round() as u32).max(if w >= 36. { 2 } else { 1 });
            let face = self.hq.update(cx, |hq, cx| hq.face_px(avatar, account, mood, accent, n, cx));
            let (iw, ih) = (28. * n as f32 / sf, 34. * n as f32 / sf);
            return div().flex_none().w(px(w.max(iw))).h(px((w * 34. / 28.).max(ih))).when_some(face, move |d, face| {
                d.child(
                    canvas(|_, _, _| {}, move |b, _, window, _| {
                        let x = (f32::from(b.origin.x) + (f32::from(b.size.width) - iw) / 2.) * sf;
                        let y = (f32::from(b.origin.y) + f32::from(b.size.height) - ih) * sf;
                        let img = Bounds::new(point(px(x.round() / sf), px(y.round() / sf)), size(px(iw), px(ih)));
                        let _ = window.paint_image(img, img, Corners::default(), face.image.clone(), 0, false);
                    })
                    .size_full(),
                )
            });
        }
        let face = self.hq.update(cx, |hq, cx| hq.face(avatar, account, mood, accent, cx));
        div().flex_none().w(px(w)).h(px(w * 1.08)).when_some(face, move |d, face| {
            d.child(
                canvas(|_, _, _| {}, move |b, _, window, _| {
                    let img = Bounds::new(b.origin + point(px(0.), px(-0.12 * w)), size(px(w), px(w * 1.25)));
                    let _ = window.paint_image(b, img, Corners::default(), face.image.clone(), 0, false);
                })
                .size_full(),
            )
        })
    }

    /// A dimmed backdrop; a click outside the card closes it.
    pub(super) fn dialog(&self, id: &'static str, max_w: f32, card: Div, close: impl Fn(&mut Self, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id(id)
            .absolute()
            .inset_0()
            .occlude()
            .p_6()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x1B18308C))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| close(this, cx)))
            .child(
                card.id(SharedString::from(format!("{id}-card")))
                    .w_full()
                    .max_w(px(max_w))
                    .p(px(28.))
                    .rounded(px(30.))
                    .bg(rgb(theme::pal().ground))
                    .flex()
                    .flex_col()
                    .gap(px(20.))
                    .text_color(rgb(theme::pal().text))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
            )
            .into_any_element()
    }

    pub(super) fn done_button(id: &'static str) -> gpui::Stateful<Div> {
        div()
            .id(id)
            .h(px(48.))
            .px(px(28.))
            .flex()
            .items_center()
            .rounded(px(16.))
            .bg(rgb(theme::pal().button))
            .font_family(FONT_TITLE)
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(17.))
            .text_color(rgb(theme::pal().button_text))
            .cursor_pointer()
            .child("Done")
    }

    /// Change avatar for one agent (desk, seat).
    pub(super) fn avatar_dialog(&self, desk: usize, seat: usize, cx: &mut Context<Self>) -> AnyElement {
        let (name, current) = {
            let hq = self.hq.read(cx);
            (hq.office.desks.get(desk).map(|d| d.name()).unwrap_or_default(), hq.avatar_of(desk, seat))
        };
        let mut cards = div().flex().flex_wrap().justify_center().gap(px(14.));
        for &a in Avatar::ALL {
            let on = current == a;
            cards = cards.child(
                div()
                    .id(SharedString::from(format!("dress-{}", a.sprite_name())))
                    .w(px(150.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .pt(px(22.))
                    .pb_4()
                    .px(px(10.))
                    .rounded(px(22.))
                    .border(px(3.))
                    .border_color(rgb(if on { theme::pal().pick } else { theme::pal().edge }))
                    .bg(rgb(theme::pal().card))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.hq.update(cx, |hq, cx| hq.set_agent_avatar(desk, seat, a, cx))))
                    .child(div().h(px(138.)).flex().items_end().child(self.character(Who(a.sprite_name(), Outfit::Tie.sprite(), "working", 0xFFC93C), 120., None, cx)))
                    .child(div().font_family(FONT_TITLE).font_weight(FontWeight::SEMIBOLD).text_size(px(18.)).child(avatar_title(a))),
            );
        }
        let close = |this: &mut Self, cx: &mut Context<Self>| {
            this.dress = None;
            cx.notify();
        };
        let card = div()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().font_family(FONT_TITLE).font_weight(FontWeight::SEMIBOLD).text_size(px(28.)).child("Change avatar"))
                    .child(div().font_family(FONT_UI).text_size(px(16.)).text_color(rgb(theme::pal().muted)).child(format!("Who works at {name}?"))),
            )
            .child(cards)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(10.))
                    .child(
                        div()
                            .id("dress-all")
                            .h(px(48.))
                            .px_5()
                            .flex()
                            .items_center()
                            .rounded(px(16.))
                            .bg(rgb(theme::pal().pill_bg))
                            .font_family(FONT_TITLE)
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(17.))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.hq.update(cx, |hq, cx| hq.use_for_everyone(current, cx));
                                close(this, cx);
                            }))
                            .child("Use for everyone"),
                    )
                    .child(Self::done_button("dress-done").on_click(cx.listener(move |this, _, _, cx| close(this, cx)))),
            );
        self.dialog("dress", 1040., card, close, cx)
    }
}
