//! The Add projects dialog (SPEC §4): pick folders inside a place, and
//! each gets an empty desk.

use crate::hq::Hq;
use crate::theme::{self, FONT_MONO, FONT_TITLE, FONT_UI};
use codes_hq_model::projects::{Folder, list_folders};
use gpui::{
    Context, Entity, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, PathPromptOptions, SharedString, Window,
    div, prelude::*, px, rgb, rgba,
};
use std::path::{Path, PathBuf};

/// The dialog is finished (added or cancelled).
pub struct Close;

enum Listing {
    Loading,
    Ready(Vec<Folder>),
    Failed(String),
}

pub struct AddProjects {
    hq: Entity<Hq>,
    places: Vec<PathBuf>,
    place: usize,
    listing: Listing,
    picked: Vec<PathBuf>,
    focus: FocusHandle,
    /// The Browse… picker failed (no portal, …).
    browse_error: Option<String>,
    /// The floor the new desks go on (D31): the open one at first.
    floor: usize,
}

impl EventEmitter<Close> for AddProjects {}

/// `/home/me/Codes` → `~/Codes`.
pub fn tilde(p: &Path) -> String {
    match std::env::var_os("HOME").map(PathBuf::from) {
        Some(home) if p.starts_with(&home) => match p.strip_prefix(&home) {
            Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => p.display().to_string(),
        },
        _ => p.display().to_string(),
    }
}

impl AddProjects {
    pub fn new(hq: Entity<Hq>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let candidates = hq.read(cx).places();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // Only places that exist get a button; checking touches the disk, so
        // it runs in the background like the folder listing.
        cx.spawn(async move |this, cx| {
            let places = cx.background_executor().spawn(async move { candidates.into_iter().filter(|p| p.is_dir()).collect() }).await;
            let _ = this.update(cx, |me: &mut Self, cx| {
                me.places = places;
                me.place = 0;
                me.load(cx);
                cx.notify();
            });
        })
        .detach();
        let floor = {
            let h = hq.read(cx);
            // The open floor, or the first with room when it is full.
            let n = h.floor_count();
            (h.floor..n).chain(0..h.floor).find(|f| h.office.has_room(*f)).unwrap_or(h.floor)
        };
        Self { hq, places: Vec::new(), place: 0, listing: Listing::Loading, picked: Vec::new(), focus, browse_error: None, floor }
    }

    /// ×: forget a place. Its folders and desks are left alone.
    fn remove_place(&mut self, i: usize, cx: &mut Context<Self>) {
        if i >= self.places.len() {
            return;
        }
        let path = self.places.remove(i);
        self.hq.update(cx, |hq, cx| hq.remove_place(&path, cx));
        if i == self.place {
            self.place = 0;
            self.load(cx);
        } else if i < self.place {
            self.place -= 1;
        }
        cx.notify();
    }

    /// Lists the current place on a background thread.
    fn load(&mut self, cx: &mut Context<Self>) {
        self.listing = Listing::Loading;
        let Some(place) = self.places.get(self.place).cloned() else {
            self.listing = Listing::Failed("No places yet. Use Browse… to pick a folder that holds your projects.".into());
            return;
        };
        let desks: Vec<PathBuf> = self.hq.read(cx).office.desks.iter().map(|d| d.path.clone()).collect();
        cx.spawn(async move |this, cx| {
            let p = place.clone();
            let result = cx.background_executor().spawn(async move { list_folders(&p, &desks) }).await;
            let _ = this.update(cx, |me, cx| {
                // Ignore a late answer for a place that is no longer shown.
                if me.places.get(me.place) == Some(&place) {
                    me.listing = match result {
                        Ok(f) => Listing::Ready(f),
                        Err(e) => Listing::Failed(format!("Can't read {}: {e}", tilde(&place))),
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn pick_place(&mut self, i: usize, cx: &mut Context<Self>) {
        if i != self.place {
            self.place = i;
            self.load(cx);
            cx.notify();
        }
    }

    /// Browse…: the desktop's folder picker (xdg portal).
    fn browse(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Use this place".into()),
        });
        cx.spawn(async move |this, cx| {
            let answer = rx.await;
            let _ = this.update(cx, |me, cx| {
                match answer {
                    Ok(Ok(Some(paths))) => {
                        if let Some(p) = paths.into_iter().next() {
                            me.hq.update(cx, |hq, cx| hq.add_place(p.clone(), cx));
                            if !me.places.contains(&p) {
                                me.places.push(p.clone());
                            }
                            let i = me.places.iter().position(|x| *x == p).unwrap_or(0);
                            me.place = usize::MAX;
                            me.pick_place(i, cx);
                        }
                    }
                    Ok(Ok(None)) | Err(_) => {}
                    Ok(Err(e)) => me.browse_error = Some(format!("The folder picker didn't open: {e}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Some(i) = self.picked.iter().position(|p| *p == path) {
            self.picked.remove(i);
        } else {
            self.picked.push(path);
        }
        cx.notify();
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        if self.picked.is_empty() {
            return;
        }
        let picked = std::mem::take(&mut self.picked);
        let floor = self.floor;
        self.hq.update(cx, |hq, cx| hq.add_desks(picked, floor, cx));
        cx.emit(Close);
    }

    fn key_down(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match ev.keystroke.key.as_str() {
            "escape" => cx.emit(Close),
            "enter" => self.add(cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

fn checkbox(on: bool, disabled: bool) -> impl IntoElement {
    let p = theme::pal();
    let bg = match (on, disabled) {
        (true, false) => p.pick,
        (true, true) => p.edge_strong,
        _ => p.card,
    };
    div()
        .flex_none()
        .size(px(20.))
        .rounded(px(5.))
        .border_2()
        .border_color(rgb(if on { bg } else { p.edge_strong }))
        .bg(rgb(bg))
        .flex()
        .items_center()
        .justify_center()
        .text_color(rgb(0xFFFFFF))
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .when(on, |d| d.child("✓"))
}

impl Render for AddProjects {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut places = div().flex().flex_wrap().gap_2();
        for (i, p) in self.places.iter().enumerate() {
            let on = i == self.place;
            places = places.child(
                div()
                    .id(("place", i))
                    .h(px(44.))
                    .pl_4()
                    .pr_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(14.))
                    .border_2()
                    .border_color(rgb(if on { theme::pal().pick } else { theme::pal().edge }))
                    .bg(rgb(theme::pal().card))
                    .font_family(FONT_MONO)
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(14.))
                    .text_color(rgb(theme::pal().text))
                    .cursor_pointer()
                    .on_click(cx.listener(move |me, _, _, cx| me.pick_place(i, cx)))
                    .child(tilde(p))
                    .child(
                        div()
                            .id(("remove-place", i))
                            .size(px(22.))
                            .rounded(px(11.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .font_family(FONT_UI)
                            .font_weight(FontWeight::NORMAL)
                            .text_size(px(15.))
                            .text_color(rgb(theme::pal().muted))
                            .hover(|d| d.bg(rgb(theme::pal().edge)).text_color(rgb(theme::pal().text)))
                            .on_click(cx.listener(move |me, _, _, cx| {
                                cx.stop_propagation();
                                me.remove_place(i, cx);
                            }))
                            .child("×"),
                    ),
            );
        }
        places = places.child(
            div()
                .id("browse")
                .h(px(44.))
                .px_4()
                .flex()
                .items_center()
                .rounded(px(14.))
                .border_2()
                .border_dashed()
                .border_color(rgb(theme::pal().edge_strong))
                .font_family(FONT_TITLE)
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(15.))
                .text_color(rgb(theme::pal().text))
                .cursor_pointer()
                .on_click(cx.listener(|me, _, _, cx| me.browse(cx)))
                .child("Browse…"),
        );

        let mut list = div()
            .id("folders")
            .h(px(344.))
            .overflow_y_scroll()
            .rounded(px(18.))
            .bg(rgb(theme::pal().card))
            .px_4()
            .py_1()
            .flex()
            .flex_col();
        match &self.listing {
            Listing::Loading => list = list.child(div().p_4().font_family(FONT_UI).text_color(rgb(theme::pal().muted)).child("Looking…")),
            Listing::Failed(e) => list = list.child(div().p_4().font_family(FONT_UI).text_color(rgb(theme::pal().muted)).child(e.clone())),
            Listing::Ready(folders) if folders.is_empty() => {
                list = list.child(div().p_4().font_family(FONT_UI).text_color(rgb(theme::pal().muted)).child("No folders here."))
            }
            Listing::Ready(folders) => {
                for (i, f) in folders.iter().enumerate() {
                    let on = f.has_desk || self.picked.contains(&f.path);
                    let path = f.path.clone();
                    let has = f.has_desk;
                    list = list.child(
                        div()
                            .id(("folder", i))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap_3()
                            .min_h(px(48.))
                            .border_b_1()
                            .border_color(rgb(theme::pal().edge))
                            .font_family(FONT_MONO)
                            .text_size(px(15.))
                            .text_color(rgb(if has { theme::pal().edge_strong } else { theme::pal().text }))
                            .when(!has, |d| d.cursor_pointer().on_click(cx.listener(move |me, _, _, cx| me.toggle(path.clone(), cx))))
                            .child(checkbox(on, has))
                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().child(f.name.clone()))
                            .when(has, |d| d.child(div().font_family(FONT_UI).text_size(px(14.)).child("Has a desk"))),
                    );
                }
            }
        }

        let n = self.picked.len();
        let label: SharedString = if n > 1 { format!("Add {n} desks").into() } else { "Add desk".into() };
        // Which floor (D31), when there is more than one. A full one can't
        // be picked; desks that don't fit go to the next floor with room.
        let floors: Vec<(String, bool)> = {
            let hq = self.hq.read(cx);
            hq.office.floors.iter().enumerate().map(|(f, fl)| (fl.name.clone(), hq.office.has_room(f))).collect()
        };
        let floor_row = (floors.len() > 1).then(|| {
            let mut row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(div().font_family(FONT_UI).text_size(px(15.)).text_color(rgb(theme::pal().muted)).mr_1().child("On floor"));
            for (f, (name, room)) in floors.into_iter().enumerate() {
                let on = f == self.floor;
                row = row.child(
                    div()
                        .id(("add-floor", f))
                        .h(px(36.))
                        .px_3()
                        .flex()
                        .items_center()
                        .rounded(px(12.))
                        .border_2()
                        .border_color(rgb(if on { theme::pal().pick } else { theme::pal().edge }))
                        .bg(rgb(theme::pal().card))
                        .font_family(FONT_TITLE)
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(15.))
                        .text_color(rgb(if room { theme::pal().text } else { theme::pal().muted }))
                        .when(room, |d| d.cursor_pointer().on_click(cx.listener(move |me, _, _, cx| {
                            me.floor = f;
                            cx.notify();
                        })))
                        .child(if room { name } else { format!("{name} (full)") }),
                );
            }
            row
        });
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x1B183088))
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .child(
                div()
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::key_down))
                    .w_full()
                    .max_w(px(560.))
                    .p(px(28.))
                    .rounded(px(30.))
                    .bg(rgb(theme::pal().ground))
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .font_family(FONT_TITLE)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(28.))
                                    .text_color(rgb(theme::pal().text))
                                    .child("Add projects"),
                            )
                            .child(
                                div()
                                    .font_family(FONT_UI)
                                    .text_size(px(16.))
                                    .text_color(rgb(theme::pal().muted))
                                    .child("Each folder you pick gets an empty desk."),
                            ),
                    )
                    .child(places)
                    .when_some(self.browse_error.clone(), |d, e| {
                        d.child(div().font_family(FONT_UI).text_size(px(14.)).text_color(rgb(0xB0364A)).child(e))
                    })
                    .child(list)
                    .children(floor_row)
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(10.))
                            .child(
                                div()
                                    .id("cancel")
                                    .h(px(48.))
                                    .px_5()
                                    .flex()
                                    .items_center()
                                    .rounded(px(16.))
                                    .font_family(FONT_TITLE)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_size(px(17.))
                                    .text_color(rgb(theme::pal().text))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(theme::pal().card_hover)))
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Close)))
                                    .child("Cancel"),
                            )
                            .child(
                                div()
                                    .id("add")
                                    .h(px(48.))
                                    .px(px(26.))
                                    .flex()
                                    .items_center()
                                    .rounded(px(16.))
                                    .bg(rgb(if n > 0 { theme::pal().button } else { theme::pal().edge }))
                                    .font_family(FONT_TITLE)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(17.))
                                    .text_color(rgb(if n > 0 { theme::pal().button_text } else { theme::pal().muted }))
                                    .when(n > 0, |d| d.cursor_pointer())
                                    .on_click(cx.listener(|me, _, _, cx| me.add(cx)))
                                    .child(label),
                            ),
                    ),
            )
    }
}
