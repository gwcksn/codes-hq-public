//! Settings (SPEC §11), Change avatar (SPEC §12), and the one way every
//! panel draws a character, in 3D or pixel art to match the office.
//!
//! This is a child module of `ui`, so it can use `Root`'s private fields.

use super::Root;
use crate::theme::{self, FONT_TITLE, FONT_UI};
use codes_hq_model::office::{Avatar, Style, Theme};
use codes_hq_model::Outfit;
use gpui::{
    AnyElement, BorderStyle, Bounds, Context, Corners, Div, FontWeight, MouseButton, SharedString, canvas, div, point,
    prelude::*, px, quad, rgb, size,
};


fn avatar_title(a: Avatar) -> &'static str {
    match a {
        Avatar::Robot => "Robot",
        Avatar::Cat => "Ginger cat",
        Avatar::Owl => "Pink owl",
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
    fn dialog(&self, id: &'static str, max_w: f32, card: Div, close: impl Fn(&mut Self, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> AnyElement {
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

    fn heading(title: &'static str, body: &'static str) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().font_family(FONT_TITLE).font_weight(FontWeight::SEMIBOLD).text_size(px(19.)).child(title))
            .child(div().font_family(FONT_UI).text_size(px(16.)).text_color(rgb(theme::pal().muted)).child(body))
    }

    fn done_button(id: &'static str) -> gpui::Stateful<Div> {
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

    pub(super) fn settings_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let settings = self.hq.read(cx).office.settings.clone();
        let def = settings.avatar.sprite_name();
        let pixel = settings.style == Style::Pixel;

        let style_card = |this: &Self, style: Style, title: &'static str, body: &'static str, cx: &mut Context<Self>| {
            let on = settings.style == style;
            let wide = if style == Style::Pixel { 112. } else { 104. };
            let thumb = div()
                .h(px(172.))
                .rounded(px(12.))
                .overflow_hidden()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .gap_1()
                .when(style == Style::ThreeD, |d| d.bg(rgb(theme::pal().floor)))
                .when(style == Style::Pixel, |d| {
                    // 24-px checks, like the pixel floor.
                    d.child(
                        canvas(|_, _, _| {}, |b, _, window, _| {
                            let [even, odd] = theme::pal().px_floor;
                            window.paint_quad(quad(b, px(0.), rgb(even), px(0.), rgb(even), BorderStyle::Solid));
                            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
                            for i in 0..(w / 24.).ceil() as i32 {
                                for j in 0..(h / 24.).ceil() as i32 {
                                    if (i + j) % 2 == 1 {
                                        let q = Bounds::new(b.origin + point(px(i as f32 * 24.), px(j as f32 * 24.)), size(px(24.), px(24.)));
                                        window.paint_quad(quad(q, px(0.), rgb(odd), px(0.), rgb(odd), BorderStyle::Solid));
                                    }
                                }
                            }
                        })
                        .absolute()
                        .inset_0(),
                    )
                })
                .child(this.character(Who(def, Outfit::Casual.sprite(), "idle", 0x2DC4CA), wide, Some(style), cx))
                .child(this.character(Who(def, Outfit::Tie.sprite(), "working", 0xFFC93C), wide, Some(style), cx));
            let radio = div()
                .flex_none()
                .size(px(20.))
                .rounded_full()
                .border(px(if on { 6. } else { 2. }))
                .border_color(rgb(if on { theme::pal().pick } else { theme::pal().edge_strong }));
            div()
                .id(title)
                .flex_1()
                .flex()
                .flex_col()
                .gap_3()
                .pt_3()
                .px_3()
                .pb_4()
                .rounded(px(22.))
                .border(px(3.))
                .border_color(rgb(if on { theme::pal().pick } else { theme::pal().edge }))
                .bg(rgb(theme::pal().card))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.hq.update(cx, |hq, cx| hq.set_style(style, cx))))
                .child(thumb)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .px_1()
                        .child(radio)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().font_family(FONT_TITLE).font_weight(FontWeight::SEMIBOLD).text_size(px(19.)).child(title))
                                .child(div().font_family(FONT_UI).text_size(px(15.)).text_color(rgb(theme::pal().muted)).child(body)),
                        ),
                )
        };
        let styles = div()
            .flex()
            .gap_4()
            .child(style_card(self, Style::ThreeD, "3D office", "Rounded characters, angled view", cx))
            .child(style_card(self, Style::Pixel, "Pixel art office", "Retro sprites, seen from above", cx));

        let mut avatars = div().flex().gap_2();
        for a in Avatar::ALL {
            let on = settings.avatar == a;
            avatars = avatars.child(
                div()
                    .id(SharedString::from(format!("def-{}", a.sprite_name())))
                    .size(px(82.))
                    .rounded(px(18.))
                    .border(px(3.))
                    .border_color(rgb(if on { theme::pal().pick } else { theme::pal().edge }))
                    .bg(rgb(theme::pal().card))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.hq.update(cx, |hq, cx| hq.set_default_avatar(a, cx))))
                    .child(self.character(Who(a.sprite_name(), Outfit::Tie.sprite(), "idle", 0xFFC93C), 56., None, cx)),
            );
        }

        // Desks per floor in 3D, columns in pixel art.
        let options: Vec<(String, bool, Option<u8>)> = if pixel {
            std::iter::once(("Auto".to_string(), settings.columns.is_none(), None))
                .chain((2..=5).map(|c| (c.to_string(), settings.columns == Some(c), Some(c))))
                .collect()
        } else {
            [5u8, 8, 11].iter().map(|&n| (n.to_string(), settings.desks_per_floor == n, Some(n))).collect()
        };
        let mut pills = div().flex().gap(px(3.)).p(px(3.)).rounded(px(15.)).bg(rgb(theme::pal().pill_bg));
        for (i, (text, on, value)) in options.into_iter().enumerate() {
            pills = pills.child(
                div()
                    .id(("opt", i))
                    .min_w(px(46.))
                    .h(px(44.))
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.))
                    .when(on, |d| d.bg(rgb(theme::pal().card)))
                    .font_family(FONT_TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(16.))
                    .text_color(rgb(if on { theme::pal().text } else { theme::pal().muted }))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.hq.update(cx, |hq, cx| match (pixel, value) {
                            (true, v) => hq.set_columns(v, cx),
                            (false, Some(n)) => hq.set_desks_per_floor(n, cx),
                            (false, None) => {}
                        })
                    }))
                    .child(text),
            );
        }
        // Office theme (D20): Auto follows Omarchy's light/dark mode.
        let mut looks = div().flex().gap(px(3.)).p(px(3.)).rounded(px(15.)).bg(rgb(theme::pal().pill_bg));
        for (i, (text, value)) in [("Auto", Theme::Auto), ("Evening", Theme::Evening), ("Night", Theme::Night)].into_iter().enumerate() {
            let on = settings.theme == value;
            looks = looks.child(
                div()
                    .id(("theme", i))
                    .min_w(px(46.))
                    .h(px(44.))
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.))
                    .when(on, |d| d.bg(rgb(theme::pal().card)))
                    .font_family(FONT_TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(16.))
                    .text_color(rgb(if on { theme::pal().text } else { theme::pal().muted }))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.hq.update(cx, |hq, cx| hq.set_theme(value, cx))))
                    .child(text),
            );
        }
        // Alert sounds (D26).
        let mut sounds = div().flex().gap(px(3.)).p(px(3.)).rounded(px(15.)).bg(rgb(theme::pal().pill_bg));
        for (i, (text, value)) in [("On", true), ("Off", false)].into_iter().enumerate() {
            let on = settings.sounds == value;
            sounds = sounds.child(
                div()
                    .id(("sounds", i))
                    .min_w(px(46.))
                    .h(px(44.))
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.))
                    .when(on, |d| d.bg(rgb(theme::pal().card)))
                    .font_family(FONT_TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(16.))
                    .text_color(rgb(if on { theme::pal().text } else { theme::pal().muted }))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.hq.update(cx, |hq, cx| hq.set_sounds(value, cx))))
                    .child(text),
            );
        }
        let theme_body: &'static str = match (settings.theme, self.hq.read(cx).omarchy_look()) {
            (Theme::Auto, theme::Look::Night) => "Follows Omarchy's light or dark theme: night now.",
            (Theme::Auto, theme::Look::Evening) => "Follows Omarchy's light or dark theme: evening now.",
            (Theme::Evening, _) => "A warm dusk, with a light terminal.",
            (Theme::Night, _) => "Stars outside, lamps on, a dark terminal.",
        };

        let (rows_title, rows_body) = if pixel {
            ("Columns", "The room grows downward and scrolls, so it never gets too wide.")
        } else {
            ("Desks per floor", "When a floor is full, the next project gets a desk upstairs.")
        };
        let row = |left: Div, right: Div| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_5()
                .pt(px(18.))
                .border_t_1()
                .border_color(rgb(theme::pal().edge))
                .child(left.flex_1().min_w(px(220.)))
                .child(right)
        };
        let card = div()
            .child(div().font_family(FONT_TITLE).font_weight(FontWeight::SEMIBOLD).text_size(px(28.)).child("Settings"))
            .child(Self::heading("Office style", "Changes how the office looks. Your sessions keep running."))
            .child(styles)
            .child(row(Self::heading("Office theme", theme_body), looks))
            .child(row(Self::heading("Avatar", "For every agent without its own."), avatars))
            .child(row(Self::heading(rows_title, rows_body), pills))
            .child(row(Self::heading("Sounds", "When an agent needs you or is done, or a command stops."), sounds))
            .child(
                div().flex().justify_end().child(Self::done_button("settings-done").on_click(cx.listener(|this, _, _, cx| {
                    this.settings_open = false;
                    cx.notify();
                }))),
            );
        self.dialog("settings", 640., card, |this, cx| {
            this.settings_open = false;
            cx.notify();
        }, cx)
    }

    /// Change avatar for one agent (desk, seat).
    pub(super) fn avatar_dialog(&self, desk: usize, seat: usize, cx: &mut Context<Self>) -> AnyElement {
        let (name, current) = {
            let hq = self.hq.read(cx);
            (hq.office.desks.get(desk).map(|d| d.name()).unwrap_or_default(), hq.avatar_of(desk, seat))
        };
        let mut cards = div().flex().gap(px(14.));
        for a in Avatar::ALL {
            let on = current == a;
            cards = cards.child(
                div()
                    .id(SharedString::from(format!("dress-{}", a.sprite_name())))
                    .flex_1()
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
        self.dialog("dress", 660., card, close, cx)
    }
}
