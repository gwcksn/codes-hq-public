//! Manage floors (E11, D31, SPEC §10a): rename in place, reorder, add,
//! remove (its desks go where you say), and click a desk to move it. The
//! floors live in `Office`; this only draws and forwards.

use super::Root;
use crate::theme::{self, FONT_UI};
use codes_hq_model::office::MAX_DESKS_PER_FLOOR;
use gpui::{AnyElement, Context, Div, ElementId, FontWeight, KeyDownEvent, SharedString, Stateful, Window, div, prelude::*, px, rgb};

/// The text field being typed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FloorField {
    /// A floor's name, renamed in place.
    Name(usize),
    /// "New floor name".
    New,
}

/// What the Floors window is doing besides listing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum FloorAsk {
    #[default]
    None,
    /// "Remove Freelance? Move its 2 desks to: …"
    Remove(usize),
    /// A desk was clicked: where should it go?
    Move(usize),
}

/// A small rounded button, filled when `strong`.
fn pill(id: impl Into<ElementId>, label: impl Into<SharedString>, strong: bool, enabled: bool) -> Stateful<Div> {
    let p = theme::pal();
    div()
        .id(id.into())
        .h(px(26.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(if strong { p.button } else { p.edge_strong }))
        .when(strong, |d| d.bg(rgb(p.button)))
        .font_family(FONT_UI)
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(12.))
        .text_color(rgb(if strong { p.button_text } else { p.text }))
        .when(enabled, |d| d.cursor_pointer().hover(|s| s.opacity(0.85)))
        .when(!enabled, |d| d.opacity(0.4))
        .child(label.into())
}

/// ↑ ↓ × at the end of a floor's row.
fn icon(id: impl Into<ElementId>, glyph: &'static str, enabled: bool) -> Stateful<Div> {
    let p = theme::pal();
    div()
        .id(id.into())
        .size(px(26.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .text_size(px(13.))
        .text_color(rgb(if enabled { p.text } else { p.edge_strong }))
        .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(rgb(p.card_hover))))
        .child(glyph)
}

impl Root {
    /// Opens Manage floors, ready to type a new floor's name.
    pub(super) fn open_floors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.floors_open = true;
        self.floor_ask = FloorAsk::None;
        self.floor_field = Some(FloorField::New);
        self.floor_text.clear();
        let f = self.floor_focus.clone();
        window.focus(&f, cx);
        self.sync_office_visible(cx);
    }

    pub(super) fn close_floors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_floor_field(cx);
        self.floors_open = false;
        self.floor_ask = FloorAsk::None;
        self.floor_field = None;
        self.focus_terminal(window, cx);
        self.sync_office_visible(cx);
    }

    /// Saves what was typed: a rename, or a new floor.
    fn commit_floor_field(&mut self, cx: &mut Context<Self>) {
        let text = std::mem::take(&mut self.floor_text);
        match self.floor_field {
            Some(FloorField::Name(f)) => self.hq.update(cx, |hq, cx| hq.rename_floor(f, &text, cx)),
            Some(FloorField::New) if !text.trim().is_empty() => {
                self.hq.update(cx, |hq, cx| {
                    hq.add_floor(&text, cx);
                });
            }
            _ => {}
        }
        self.floor_field = Some(FloorField::New);
    }

    /// Starts typing in a field; the one before is saved.
    fn edit_floor_field(&mut self, field: FloorField, window: &mut Window, cx: &mut Context<Self>) {
        if self.floor_field != Some(field) {
            self.commit_floor_field(cx);
            self.floor_text = match field {
                FloorField::Name(f) => self.hq.read(cx).office.floors.get(f).map(|f| f.name.clone()).unwrap_or_default(),
                FloorField::New => String::new(),
            };
            self.floor_field = Some(field);
        }
        let f = self.floor_focus.clone();
        window.focus(&f, cx);
        cx.notify();
    }

    pub(super) fn floor_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = &k.modifiers;
        match k.key.as_str() {
            "enter" => self.commit_floor_field(cx),
            "escape" => {
                if matches!(self.floor_field, Some(FloorField::Name(_))) || !self.floor_text.is_empty() || self.floor_ask != FloorAsk::None {
                    // First Esc stops editing or asking; the next one closes.
                    self.floor_text.clear();
                    self.floor_field = Some(FloorField::New);
                    self.floor_ask = FloorAsk::None;
                } else {
                    self.close_floors(window, cx);
                }
            }
            "backspace" => {
                self.floor_text.pop();
            }
            "v" if m.control => {
                if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    self.floor_text.push_str(t.lines().next().unwrap_or_default());
                }
            }
            _ => match &k.key_char {
                Some(c) if !m.control && !m.alt && !m.platform && self.floor_text.chars().count() < 40 => self.floor_text.push_str(c),
                _ => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// A text field: what was typed with a caret, or its placeholder.
    fn floor_input(&self, field: FloorField, value: String, placeholder: &'static str, bold: bool, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = theme::pal();
        let editing = self.floor_field == Some(field) && self.floor_focus.is_focused(window);
        let text = if editing { self.floor_text.clone() } else { value };
        let id: ElementId = match field {
            FloorField::Name(f) => ("floor-name", f).into(),
            FloorField::New => "floor-new".into(),
        };
        div()
            .id(id)
            .h(px(28.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(if editing { p.pick } else { p.edge }))
            .bg(rgb(p.ground))
            .font_family(FONT_UI)
            .font_weight(if bold { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
            .text_size(px(13.))
            .cursor_text()
            .on_click(cx.listener(move |this, _, window, cx| this.edit_floor_field(field, window, cx)))
            .when(text.is_empty(), |d| d.child(div().text_color(rgb(p.muted)).font_weight(FontWeight::NORMAL).child(placeholder)))
            .when(!text.is_empty(), |d| d.child(div().text_color(rgb(p.text)).child(text)))
            .when(editing, |d| d.child(div().ml(px(1.)).w(px(1.5)).h(px(15.)).bg(rgb(p.text))))
    }

    /// Manage floors as a page on the office side (D34): the building as a
    /// cross-section, last floor on top, "+ Build a floor" above the roof.
    pub(super) fn floors_page(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = theme::pal();
        let (floors, desks): (Vec<String>, Vec<(usize, String, usize)>) = {
            let hq = self.hq.read(cx);
            (
                hq.office.floors.iter().map(|f| f.name.clone()).collect(),
                hq.office.desks.iter().enumerate().map(|(i, d)| (i, d.name(), d.floor)).collect(),
            )
        };
        let n = floors.len();
        let count = |f: usize| desks.iter().filter(|d| d.2 == f).count();
        let slab = |w: f32| div().h(px(w)).bg(rgb(p.trim)).border_x_1().border_color(rgb(p.trim_line));

        // Above the roof: a dashed storey to build the next floor.
        let build = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .p(px(10.))
            .mx(px(6.))
            .rounded_t(px(10.))
            .border_1()
            .border_dashed()
            .border_color(rgb(p.edge_strong))
            .child(div().flex_none().font_family(FONT_UI).font_weight(FontWeight::SEMIBOLD).text_size(px(13.)).text_color(rgb(p.muted)).child("+ Build a floor"))
            .child(self.floor_input(FloorField::New, String::new(), "New floor name", false, window, cx).flex_1())
            .child(pill("add-floor", "Build", true, true).h(px(28.)).on_click(cx.listener(|this, _, window, cx| {
                if this.floor_field != Some(FloorField::New) {
                    this.edit_floor_field(FloorField::New, window, cx);
                }
                // An empty name still makes a floor: "Floor 4".
                let text = std::mem::take(&mut this.floor_text);
                this.hq.update(cx, |hq, cx| {
                    hq.add_floor(&text, cx);
                });
                cx.notify();
            })));
        let roof = div().h(px(8.)).rounded_t(px(4.)).bg(rgb(p.trim)).border_1().border_color(rgb(p.trim_line));

        let mut building = div().flex().flex_col().child(build).child(roof);
        for f in (0..n).rev() {
            let name = &floors[f];
            let here: Vec<&(usize, String, usize)> = desks.iter().filter(|d| d.2 == f).collect();
            let c = here.len();
            let badge = div()
                .flex_none()
                .size(px(20.))
                .rounded_full()
                .border_1()
                .border_color(rgb(p.edge_strong))
                .flex()
                .items_center()
                .justify_center()
                .font_family(FONT_UI)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(11.))
                .text_color(rgb(p.muted))
                .child((f + 1).to_string());
            // The top storey is the last floor, so "up" moves it later in the list.
            let (up, down) = (f + 1 < n, f > 0);
            let head = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(badge)
                .child(self.floor_input(FloorField::Name(f), name.clone(), "Floor name", true, window, cx).flex_1())
                .child(
                    div()
                        .flex_none()
                        .w(px(52.))
                        .font_family(FONT_UI)
                        .text_size(px(12.))
                        .text_color(rgb(p.muted))
                        .child(if c == 1 { "1 desk".to_string() } else { format!("{c} desks") }),
                )
                .child(icon(("floor-up", f), "↑", up).when(up, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        this.commit_floor_field(cx);
                        this.hq.update(cx, |hq, cx| hq.move_floor(f, false, cx));
                    }))
                }))
                .child(icon(("floor-down", f), "↓", down).when(down, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        this.commit_floor_field(cx);
                        this.hq.update(cx, |hq, cx| hq.move_floor(f, true, cx));
                    }))
                }))
                .child(icon(("floor-remove", f), "×", n > 1).when(n > 1, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        this.commit_floor_field(cx);
                        let empty = this.hq.read(cx).office.floor_len(f) == 0;
                        if empty {
                            this.hq.update(cx, |hq, cx| {
                                hq.remove_floor(f, 0, cx);
                            });
                            this.floor_ask = FloorAsk::None;
                        } else {
                            this.floor_ask = FloorAsk::Remove(f);
                        }
                        cx.notify();
                    }))
                }));
            // The desks stand on the floor like doors.
            let mut doors = div().flex().flex_wrap().items_end().gap(px(6.)).pl(px(28.));
            for (i, dname, _) in &here {
                let i = *i;
                let on = self.floor_ask == FloorAsk::Move(i);
                doors = doors.child(
                    div()
                        .id(("floor-desk", i))
                        .h(px(26.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded_t(px(6.))
                        .border_1()
                        .border_b(px(2.))
                        .border_color(rgb(if on { p.pick } else { p.edge }))
                        .bg(rgb(p.pill_bg))
                        .font_family(FONT_UI)
                        .text_size(px(12.))
                        .text_color(rgb(p.text))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(p.card_hover)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.floor_ask = if this.floor_ask == FloorAsk::Move(i) { FloorAsk::None } else { FloorAsk::Move(i) };
                            cx.notify();
                        }))
                        .child(dname.clone()),
                );
            }
            if here.is_empty() {
                doors = doors.child(div().h(px(26.)).flex().items_center().font_family(FONT_UI).text_size(px(12.)).text_color(rgb(p.muted)).child("No desks yet"));
            }
            // Where a clicked desk goes, or where a removed floor's desks go.
            let ask: Option<Div> = match self.floor_ask {
                FloorAsk::Move(i) if desks.get(i).is_some_and(|d| d.2 == f) => {
                    let mut row = div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.))
                        .pl(px(28.))
                        .child(div().font_family(FONT_UI).text_size(px(12.)).child(format!("Move {} to:", desks[i].1)));
                    for (t, tname) in floors.iter().enumerate().filter(|(t, _)| *t != f) {
                        let room = count(t) < MAX_DESKS_PER_FLOOR;
                        row = row.child(pill(("move-to", t), if room { tname.clone() } else { format!("{tname} (full)") }, true, room).when(room, |d| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                this.floor_ask = FloorAsk::None;
                                this.hq.update(cx, |hq, cx| hq.move_desk(i, t, cx));
                            }))
                        }));
                    }
                    if n == 1 {
                        row = row.child(div().font_family(FONT_UI).text_size(px(12.)).text_color(rgb(p.muted)).child("Build a floor first."));
                    }
                    Some(row.child(pill("move-cancel", "Cancel", false, true).on_click(cx.listener(|this, _, _, cx| {
                        this.floor_ask = FloorAsk::None;
                        cx.notify();
                    }))))
                }
                FloorAsk::Remove(r) if r == f => {
                    let mut row = div().flex().flex_wrap().items_center().gap(px(6.));
                    for (t, tname) in floors.iter().enumerate().filter(|(t, _)| *t != f) {
                        let room = count(t) + c <= MAX_DESKS_PER_FLOOR;
                        row = row.child(pill(("remove-to", t), if room { tname.clone() } else { format!("{tname} (no room)") }, true, room).when(room, |d| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                this.floor_ask = FloorAsk::None;
                                this.hq.update(cx, |hq, cx| {
                                    hq.remove_floor(f, t, cx);
                                });
                            }))
                        }));
                    }
                    row = row.child(pill("remove-keep", "Keep floor", false, true).on_click(cx.listener(|this, _, _, cx| {
                        this.floor_ask = FloorAsk::None;
                        cx.notify();
                    })));
                    Some(
                        div()
                            .p(px(10.))
                            .rounded(px(8.))
                            .bg(rgb(p.term_alert))
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(div().font_family(FONT_UI).text_size(px(12.)).child(format!(
                                "Remove {name}? Move its {} to:",
                                if c == 1 { "desk".to_string() } else { format!("{c} desks") }
                            )))
                            .child(row),
                    )
                }
                _ => None,
            };
            building = building
                .when(f + 1 < n, |b| b.child(slab(3.)))
                .child(
                    div()
                        .px(px(12.))
                        .py(px(10.))
                        .bg(rgb(p.card))
                        .border_x_1()
                        .border_color(rgb(p.trim_line))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(head)
                        .child(doors)
                        .children(ask),
                );
        }
        // The ground, a little wider than the walls.
        building = building.child(div().h(px(5.)).mx(px(-8.)).rounded(px(3.)).bg(rgb(p.trim_line)));

        let body = div()
            .track_focus(&self.floor_focus)
            .on_key_down(cx.listener(Self::floor_key))
            .flex()
            .flex_col()
            .gap(px(10.))
            .px(px(8.))
            .child(building)
            .child(
                div()
                    .font_family(FONT_UI)
                    .text_size(px(12.))
                    .text_color(rgb(p.muted))
                    .child(format!("A floor has room for {MAX_DESKS_PER_FLOOR} desks. Click a desk to move it.")),
            );
        self.page("floors-page", "Floors", "Group your projects any way you like", |this, window, cx| this.close_floors(window, cx), body, cx)
            .into_any_element()
    }
}

impl Root {
    /// "Work ▾" in the desk header (E11Move): its floor, and a menu to
    /// move the desk. A full floor can't be picked.
    pub(super) fn floor_picker(&self, desk: usize, cx: &mut Context<Self>) -> AnyElement {
        let p = theme::pal();
        let (current, floors): (usize, Vec<(String, bool)>) = {
            let hq = self.hq.read(cx);
            let cur = hq.floor_of(desk);
            (cur, hq.office.floors.iter().enumerate().map(|(f, fl)| (fl.name.clone(), f == cur || hq.office.has_room(f))).collect())
        };
        let name = floors.get(current).map(|f| f.0.clone()).unwrap_or_default();
        let open = self.floor_menu;
        let mut menu = div()
            .absolute()
            .top(px(22.))
            // The picker sits at the header's right end: open leftwards.
            .right(px(0.))
            .min_w(px(220.))
            .p(px(6.))
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(p.term_border))
            .bg(rgb(p.term_bg))
            .shadow_lg()
            .flex()
            .flex_col()
            .font_family(FONT_UI)
            .text_size(px(14.))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.floor_menu = false;
                cx.notify();
            }))
            .child(div().px(px(10.)).py(px(6.)).text_size(px(13.)).text_color(rgb(p.term_muted)).child("Move this desk to"));
        for (f, (fname, ok)) in floors.into_iter().enumerate() {
            let here = f == current;
            menu = menu.child(
                div()
                    .id(("move-desk-to", f))
                    .h(px(32.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .text_color(rgb(if ok { p.term_text } else { p.term_muted }))
                    .when(ok && !here, |d| d.cursor_pointer().hover(|s| s.bg(rgb(p.term_panel))))
                    .child(div().flex_1().child(if ok { fname } else { format!("{fname} (full)") }))
                    .when(here, |d| d.child("✓"))
                    .when(ok && !here, |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| {
                            this.floor_menu = false;
                            this.hq.update(cx, |hq, cx| hq.move_desk(desk, f, cx));
                        }))
                    }),
            );
        }
        menu = menu.child(div().h(px(1.)).my(px(4.)).bg(rgb(p.term_border))).child(
            div()
                .id("menu-manage-floors")
                .h(px(32.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .text_color(rgb(p.term_muted))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(p.term_panel)))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.floor_menu = false;
                    this.open_floors(window, cx);
                }))
                .child("Manage floors"),
        );
        div()
            .relative()
            .flex_none()
            .child(
                div()
                    .id("floor-picker")
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(4.))
                    .rounded(px(5.))
                    .text_color(rgb(p.term_text))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(p.term_panel)))
                    // Not a window drag: this is a button.
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    // Opens only: a click outside the menu (this one too) closes it.
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.floor_menu = true;
                        cx.notify();
                    }))
                    .child(name)
                    .child(div().text_size(px(10.)).child("▾")),
            )
            .when(open, |d| d.child(gpui::deferred(menu).with_priority(1)))
            .into_any_element()
    }
}
