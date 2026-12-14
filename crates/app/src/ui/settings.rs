//! Settings (SPEC §11, D33): a page in place of the office, so the agent's
//! terminal stays on the right. Sized like the office header: 13 px labels,
//! 12 px notes, 26–30 px controls.
//!
//! A child module of `ui`, so it can use `Root`'s private fields.

use super::{Root, Who};
use crate::theme::{self, FONT_TITLE, FONT_UI};
use codes_hq_model::Outfit;
use codes_hq_model::config::Motion;
use codes_hq_model::office::{Avatar, Style, Theme};
use gpui::{
    AnyElement, BorderStyle, Bounds, Context, Div, FontWeight, SharedString, Window, canvas, div, point, prelude::*, px,
    quad, rgb, size,
};

/// The page's widest column, so rows don't stretch across a wide office side.
const PAGE_W: f32 = 560.;

impl Root {
    /// Opens or closes Settings.
    pub(super) fn set_settings(&mut self, open: bool, cx: &mut Context<Self>) {
        self.settings_open = open;
        self.sync_office_visible(cx);
    }

    /// The room animates only while it's on screen: the window visible, no
    /// page over it and the office not folded. Every path that changes one
    /// of these comes through here.
    pub(super) fn sync_office_visible(&mut self, cx: &mut Context<Self>) {
        let hq = self.hq.read(cx);
        let shown = hq.window_shown && !self.settings_open && !self.floors_open && hq.office.settings.office_fold == codes_hq_model::Fold::Open;
        self.office.update(cx, |o, cx| o.set_visible(shown, cx));
        cx.notify();
    }

    /// A page on the office side (D33): a header like the office's with a
    /// back button, then a scrolling column at most `PAGE_W` wide.
    pub(super) fn page(
        &self,
        id: &'static str,
        title: &'static str,
        subtitle: &'static str,
        back: fn(&mut Root, &mut Window, &mut Context<Root>),
        body: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let pal = theme::pal();
        let back = div()
            .id(SharedString::from(format!("{id}-back")))
            .flex_none()
            .size(px(30.))
            .rounded(px(8.))
            .bg(rgb(pal.card))
            .shadow_sm()
            .cursor_pointer()
            .hover(|s| s.bg(rgb(pal.card_hover)))
            .on_click(cx.listener(move |this, _, window, cx| back(this, window, cx)))
            .child(canvas(|_, _, _| {}, |b, _, window, _| back_arrow(b, window, theme::pal().text)).size_full());
        let header = self
            .grab_area(div(), cx)
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .pt(px(14.))
            .pb_2()
            .pl(px(super::LIGHTS_ROOM))
            .pr_4()
            .child(back)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().font_family(FONT_TITLE).font_weight(FontWeight::SEMIBOLD).text_size(px(17.)).text_color(rgb(pal.text)).child(title))
                    .child(div().font_family(FONT_UI).text_size(px(13.)).text_color(rgb(pal.muted)).child(subtitle)),
            );
        let body = div()
            .id(SharedString::from(format!("{id}-scroll")))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pt_2()
            .pb_6()
            .px_5()
            .child(div().w_full().max_w(px(PAGE_W)).child(body));
        let sky = pal.sky;
        div()
            .id(id)
            .size_full()
            .flex()
            .flex_col()
            .bg(gpui::linear_gradient(180., gpui::linear_color_stop(rgb(sky[0]), 0.), gpui::linear_color_stop(rgb(sky[2]), 1.)))
            .text_color(rgb(pal.text))
            .child(header)
            .child(body)
    }

    pub(super) fn settings_page(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let pal = theme::pal();
        let settings = self.hq.read(cx).office.settings.clone();
        let pixel = settings.style == Style::Pixel;

        // Office style: two small cards.
        let styles = div()
            .flex()
            .flex_wrap()
            .gap(px(10.))
            .child(self.style_card(Style::ThreeD, "3D office", "Rounded characters, angled view", settings.style, settings.avatar, cx))
            .child(self.style_card(Style::Pixel, "Pixel art", "Retro sprites, seen from above", settings.style, settings.avatar, cx));

        let theme_note: &'static str = match (settings.theme, self.hq.read(cx).omarchy_look()) {
            (Theme::Auto, theme::Look::Night) => "Follows Omarchy's light or dark theme: night now.",
            (Theme::Auto, theme::Look::Evening) => "Follows Omarchy's light or dark theme: evening now.",
            (Theme::Evening, _) => "A warm dusk, with a light terminal.",
            (Theme::Night, _) => "Stars outside, lamps on, a dark terminal.",
        };
        let looks = segmented(
            "theme",
            [("Auto", Theme::Auto), ("Evening", Theme::Evening), ("Night", Theme::Night)].map(|(t, v)| (t.to_string(), settings.theme == v, v)),
            cx,
            |hq, v, cx| hq.set_theme(v, cx),
        );

        let mut avatars = div().flex().flex_wrap().gap(px(6.));
        for &a in Avatar::ALL {
            let on = settings.avatar == a;
            avatars = avatars.child(
                div()
                    .id(SharedString::from(format!("def-{}", a.sprite_name())))
                    .size(px(52.))
                    .rounded(px(10.))
                    .border(px(2.))
                    .border_color(rgb(if on { pal.pick } else { pal.edge }))
                    .bg(rgb(pal.ground))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(pal.card_hover)))
                    .on_click(cx.listener(move |this, _, _, cx| this.hq.update(cx, |hq, cx| hq.set_default_avatar(a, cx))))
                    .child(self.character(Who(a.sprite_name(), Outfit::Tie.sprite(), "idle", 0xFFC93C), 36., None, cx)),
            );
        }

        let floors = self.hq.read(cx).floor_count();
        let floors_note = if floors == 1 { "One floor. Add more to group your projects.".to_string() } else { format!("{floors} floors. Each holds up to 11 desks.") };
        let manage = div()
            .id("settings-floors")
            .flex_none()
            .h(px(30.))
            .px(px(12.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(pal.edge_strong))
            .bg(rgb(pal.ground))
            .font_family(FONT_UI)
            .font_weight(FontWeight::MEDIUM)
            .text_size(px(13.))
            .text_color(rgb(pal.text))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(pal.card_hover)))
            // Settings stays open behind Floors, so closing it comes back here.
            .on_click(cx.listener(|this, _, window, cx| this.open_floors(window, cx)))
            .child("Manage floors");

        // Columns in pixel art. Floors replaced "Desks per floor" (D31).
        let columns = segmented(
            "columns",
            std::iter::once(("Auto".to_string(), settings.columns.is_none(), None))
                .chain((2..=5u8).map(|c| (c.to_string(), settings.columns == Some(c), Some(c)))),
            cx,
            |hq, v, cx| hq.set_columns(v, cx),
        );
        // Alert sounds (D26).
        let sounds = segmented(
            "sounds",
            [("On", true), ("Off", false)].map(|(t, v)| (t.to_string(), settings.sounds == v, v)),
            cx,
            |hq, v, cx| hq.set_sounds(v, cx),
        );
        // Office life (E9).
        let life = segmented(
            "life",
            [("On", true), ("Off", false)].map(|(t, v)| (t.to_string(), settings.life == v, v)),
            cx,
            |hq, v, cx| hq.set_life(v, cx),
        );
        let life_note = if self.hq.read(cx).config.motion == Motion::Reduced {
            "Reduced motion in config.toml keeps everyone seated."
        } else {
            "Idle agents get coffee, nap, chat or play, and run back when work arrives."
        };

        let office = section("Office")
            .child(panel().child(stacked("Style", "Changes how the office looks. Your sessions keep running.", styles)))
            .child(
                panel()
                    .child(row("Theme", theme_note, looks, false))
                    .child(row("Avatar", "For every agent without its own.", avatars, true))
                    .child(row("Floors", floors_note, manage, true))
                    .child(row("Life", life_note, life, true))
                    .when(pixel, |p| p.child(row("Columns", "Each floor's room grows downward and scrolls.", columns, true))),
            );
        let alerts = section("Alerts").child(panel().child(row("Sounds", "When an agent needs you or is done, or a command stops.", sounds, false)));

        let agents = self.agents_section(window, cx);
        let body = div().flex().flex_col().gap(px(18.)).child(office).child(agents).child(alerts);
        self.page("settings-page", "Settings", "Saved as you change them", |this, window, cx| {
            this.set_settings(false, cx);
            this.focus_terminal(window, cx);
        }, body, cx)
        .into_any_element()
    }

    /// One office style: a small preview of two characters, a radio, a name.
    fn style_card(&self, style: Style, title: &'static str, note: &'static str, current: Style, avatar: Avatar, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let pal = theme::pal();
        let on = current == style;
        let def = avatar.sprite_name();
        let wide = if style == Style::Pixel { 60. } else { 56. };
        let thumb = div()
            .h(px(96.))
            .rounded(px(8.))
            .overflow_hidden()
            .relative()
            .flex()
            .items_end()
            .justify_center()
            .gap_1()
            .pb_1()
            .when(style == Style::ThreeD, |d| d.bg(rgb(pal.floor)))
            .when(style == Style::Pixel, |d| {
                // 12-px checks, like the pixel floor at half size.
                d.child(
                    canvas(|_, _, _| {}, |b, _, window, _| {
                        let [even, odd] = theme::pal().px_floor;
                        window.paint_quad(quad(b, px(0.), rgb(even), px(0.), rgb(even), BorderStyle::Solid));
                        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
                        for i in 0..(w / 12.).ceil() as i32 {
                            for j in 0..(h / 12.).ceil() as i32 {
                                if (i + j) % 2 == 1 {
                                    let q = Bounds::new(b.origin + point(px(i as f32 * 12.), px(j as f32 * 12.)), size(px(12.), px(12.)));
                                    window.paint_quad(quad(q, px(0.), rgb(odd), px(0.), rgb(odd), BorderStyle::Solid));
                                }
                            }
                        }
                    })
                    .absolute()
                    .inset_0(),
                )
            })
            .child(self.character(Who(def, Outfit::Casual.sprite(), "idle", 0x2DC4CA), wide, Some(style), cx))
            .child(self.character(Who(def, Outfit::Tie.sprite(), "working", 0xFFC93C), wide, Some(style), cx));
        let radio = div()
            .flex_none()
            .size(px(14.))
            .rounded_full()
            .border(px(if on { 4. } else { 1.5 }))
            .border_color(rgb(if on { pal.pick } else { pal.edge_strong }));
        div()
            .id(title)
            .flex_1()
            .min_w(px(170.))
            .max_w(px(240.))
            .flex()
            .flex_col()
            .gap_2()
            .p(px(6.))
            .pb(px(8.))
            .rounded(px(10.))
            .border(px(2.))
            .border_color(rgb(if on { pal.pick } else { pal.edge }))
            .bg(rgb(pal.ground))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.hq.update(cx, |hq, cx| hq.set_style(style, cx))))
            .child(thumb)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px_1()
                    .child(radio)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().font_family(FONT_UI).font_weight(FontWeight::SEMIBOLD).text_size(px(13.)).child(title))
                            .child(div().font_family(FONT_UI).text_size(px(12.)).text_color(rgb(pal.muted)).child(note)),
                    ),
            )
    }
}

/// A group of panels with a small caption above.
pub(super) fn section(title: &'static str) -> Div {
    div().flex().flex_col().gap(px(8.)).child(
        div().px_1().font_family(FONT_UI).font_weight(FontWeight::SEMIBOLD).text_size(px(12.)).text_color(rgb(theme::pal().muted)).child(title),
    )
}

/// A rounded panel that holds rows.
pub(super) fn panel() -> Div {
    let pal = theme::pal();
    div().flex().flex_col().rounded(px(10.)).border_1().border_color(rgb(pal.edge)).bg(rgb(pal.card))
}

/// A setting's name and what it does.
pub(super) fn label(title: &'static str, note: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(div().font_family(FONT_UI).font_weight(FontWeight::SEMIBOLD).text_size(px(13.)).child(title))
        .child(div().font_family(FONT_UI).text_size(px(12.)).text_color(rgb(theme::pal().muted)).child(note.into()))
}

/// Name on the left, control on the right; wraps when narrow.
pub(super) fn row(title: &'static str, note: impl Into<SharedString>, control: impl IntoElement, rule: bool) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x(px(16.))
        .gap_y(px(8.))
        .py(px(12.))
        .px(px(14.))
        .when(rule, |d| d.border_t_1().border_color(rgb(theme::pal().edge)))
        .child(label(title, note).flex_1().min_w(px(180.)))
        .child(control)
}

/// Name above, a wide control below.
fn stacked(title: &'static str, note: &'static str, control: impl IntoElement) -> Div {
    div().flex().flex_col().gap(px(10.)).py(px(12.)).px(px(14.)).child(label(title, note)).child(control)
}

/// Pills where one is picked. Each option is (text, picked, value).
fn segmented<T: Copy + 'static>(
    id: &'static str,
    options: impl IntoIterator<Item = (String, bool, T)>,
    cx: &mut Context<Root>,
    pick: fn(&mut crate::hq::Hq, T, &mut Context<crate::hq::Hq>),
) -> Div {
    let pal = theme::pal();
    let mut pills = div().flex_none().flex().gap(px(2.)).p(px(2.)).rounded(px(8.)).bg(rgb(pal.pill_bg));
    for (i, (text, on, value)) in options.into_iter().enumerate() {
        pills = pills.child(
            div()
                .id((id, i))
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
                .on_click(cx.listener(move |this, _, _, cx| this.hq.update(cx, |hq, cx| pick(hq, value, cx))))
                .child(text),
        );
    }
    pills
}

/// A left arrow for Back (16 px, centred).
fn back_arrow(b: Bounds<gpui::Pixels>, window: &mut Window, ink: u32) {
    let c = b.center();
    let mut p = gpui::PathBuilder::stroke(px(1.8));
    p.move_to(point(c.x + px(6.), c.y));
    p.line_to(point(c.x - px(6.), c.y));
    p.move_to(point(c.x - px(1.), c.y - px(5.)));
    p.line_to(point(c.x - px(6.), c.y));
    p.line_to(point(c.x - px(1.), c.y + px(5.)));
    if let Ok(path) = p.build() {
        window.paint_path(path, rgb(ink));
    }
}
