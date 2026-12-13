//! The pixel office (RENDERING.md "Pixel room"). Scene units are art
//! pixels; the camera scales them by a whole number of device pixels, and
//! every picture is enlarged to exactly that size beforehand, so nothing
//! blurs. Sizes of text boxes are the prototype's, which works at 3 units
//! per art pixel.

use super::{DeskInfo, Hit, HitKind, Item, OfficeView, Shape};
use crate::assets::{self, ImageKey};
use crate::theme;
use codes_hq_model::State;
use gpui::Context;
use std::time::Instant;

/// One cell: 72 × 50 art pixels. Rows start below the 37-pixel wall.
pub const CELL_W: f32 = 72.;
pub const CELL_H: f32 = 50.;
pub const ROWS_TOP: f32 = 37.;
const ARRIVE_SECONDS: f32 = 0.4;

/// Columns, rows and scale for the room in a view of `w` × `h`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub cols: u32,
    pub rows: u32,
    /// Device pixels per art pixel: a whole number.
    pub n: u32,
    /// Logical pixels per art pixel (`n / scale factor`).
    pub s: f32,
}

impl Layout {
    pub fn width(&self) -> f32 {
        CELL_W * self.cols as f32
    }

    pub fn height(&self) -> f32 {
        assets::pixel_room_height(self.rows) as f32
    }
}

/// The prototype's rule: Auto tries 2–6 columns and takes the one that
/// shows the whole room biggest; under 0.75× it uses `width / 190` columns
/// and scrolls. A set number of columns fills the width and scrolls. Room
/// scale is capped at 5/3 and, from 1 up, goes in thirds; then it is made
/// a whole number of device pixels per art pixel.
pub fn layout(desks: usize, columns: Option<u8>, w: f32, h: f32, scale_factor: f32) -> Layout {
    let cells = desks + 1; // the coffee corner; Add project is the header button
    let rows = |c: u32| cells.div_ceil(c as usize).max(1) as u32;
    // In the prototype's units: 216 per column, 120 + 150 per row.
    let size = |c: u32| (216. * c as f32, 120. + 150. * rows(c) as f32);
    let fit = |c: u32| {
        let (pw, ph) = size(c);
        (w / pw).min(h / ph)
    };
    let (cols, best) = match columns {
        Some(c) => (c.clamp(2, 6) as u32, None),
        None => {
            let (c, k) = (2..=6).map(|c| (c, fit(c))).fold((2, f32::MIN), |a, b| if b.1 > a.1 { b } else { a });
            if k >= 0.75 { (c, Some(k)) } else { (((w / 190.) as u32).clamp(2, 6), None) }
        }
    };
    let (pw, ph) = size(cols);
    // Leave room for a scroll bar when it won't fit the height.
    let scrolls = ph * (w / pw) > h;
    let fill = (5. / 3_f32).min((w - if scrolls { 12. } else { 0. }) / pw);
    let want = best.map_or(fill, |k| fill.min(k));
    let pf = if want >= 1. { (want * 3.).floor() / 3. } else { want };
    let n = ((3. * pf * scale_factor) + 1e-3).floor().max(1.) as u32;
    Layout { cols, rows: rows(cols), n, s: n as f32 / scale_factor }
}

/// Top-left of cell `i` (0 is the first desk; the coffee corner comes before it).
pub fn cell_origin(i: usize, cols: u32) -> (f32, f32) {
    let k = i + 1;
    let (c, r) = (k % cols as usize, k / cols as usize);
    (c as f32 * CELL_W, ROWS_TOP + r as f32 * CELL_H)
}

/// The desk floor, 64 × 38 at (4, 7) with its corners cut, as the prototype draws it.
fn rug(x: f32, y: f32) -> Vec<(f32, f32)> {
    [
        (6., 7.), (66., 7.), (66., 8.), (67., 8.), (67., 9.), (68., 9.), (68., 43.), (67., 43.), (67., 44.), (66., 44.),
        (66., 45.), (6., 45.), (6., 44.), (5., 44.), (5., 43.), (4., 43.), (4., 9.), (5., 9.), (5., 8.), (6., 8.),
    ]
    .iter()
    .map(|&(a, b)| (x + a, y + b))
    .collect()
}

/// The 2-pixel ring around a selected (or hovered) desk floor.
fn ring(x: f32, y: f32) -> Vec<(f32, f32, f32, f32)> {
    vec![(x + 4., y + 6., 64., 2.), (x + 4., y + 44., 64., 2.), (x + 3., y + 7., 2., 38.), (x + 67., y + 7., 2., 38.)]
}

/// What changes every frame: the selection, time and motion.
pub(super) struct Frame {
    pub selected: Option<usize>,
    pub active: usize,
    pub reduced: bool,
    pub t: f32,
    pub now: Instant,
}

pub(super) struct PixelScene {
    pub(super) items: Vec<Item>,
    pub(super) hits: Vec<Hit>,
    pub layout: Layout,
}

impl OfficeView {
    pub(super) fn pixel_scene(
        &mut self,
        desks: &[DeskInfo],
        layout: Layout,
        floor: &super::life::Floor,
        frame: Frame,
        cx: &mut Context<Self>,
    ) -> PixelScene {
        let Frame { selected, active, reduced, t, now } = frame;
        let n = layout.n;
        let mut items = Vec::new();
        let mut hits = Vec::new();
        let cols = layout.cols;
        // What a walker may pass behind, per desk: drawn again over it (life.rs).
        let mut occluders = super::life::Occluders::new();

        let pal = theme::pal();
        if let Some(l) = self.image(ImageKey::PixelRoom { cols, rows: layout.rows, n, night: pal.night }, cx) {
            items.push(Item::Image { img: l.image.clone(), frame: 0, x: 0., y: 0., w: layout.width(), h: layout.height() });
        }

        // Desk floors, rings and desks.
        for (i, d) in desks.iter().enumerate() {
            let (x, y) = cell_origin(i, cols);
            items.push(Item::Poly(rug(x, y), theme::rug(d.state)));
            // Night: the lamp over the desk lights the middle of its rug.
            if pal.night {
                let glow = vec![(x + 10., y + 11., 52., 30.), (x + 18., y + 15., 36., 22.), (x + 26., y + 19., 20., 14.)];
                for r in glow {
                    items.push(Item::Rects { rects: vec![r], color: theme::LAMP_LIGHT, alpha: 0.12 });
                }
            }
            if selected == Some(d.index) {
                items.push(Item::Rects { rects: ring(x, y), color: pal.text, alpha: 1.0 });
            } else if matches!(self.hovered, Some(HitKind::Desk(h) | HitKind::Quick(h) | HitKind::Agent(h, _)) if h == d.index) {
                items.push(Item::Rects { rects: ring(x, y), color: pal.text, alpha: 0.3 });
            }
            hits.push(Hit { kind: HitKind::Desk(d.index), shape: Shape::Rect(x + 4., y + 6., 64., 40.) });
            let key = ImageKey::PixelTile {
                name: format!("desk{}", d.index % 3),
                tints: vec![("desk_chair_tint", d.accent), ("desk_screen_tint", theme::state_screen(d.state))],
                n,
            };
            if let Some(l) = self.image(key, cx) {
                let tile = Item::Image { img: l.image.clone(), frame: 0, x, y, w: CELL_W, h: CELL_H };
                occluders.entry(i).or_default().push(tile.clone());
                items.push(tile);
            }
        }
        // Night: a pendant lamp over each desk, under the agents and bubbles.
        if pal.night {
            for i in 0..desks.len() {
                let (x, y) = cell_origin(i, cols);
                let lamp = Item::PxPendant { x: x + 46., y: y + 4., top: y - 1. };
                occluders.entry(i).or_default().push(lamp.clone());
                items.push(lamp);
            }
        }

        // Per desk, later desks on top: symbols, label, +, agents, badges, bubbles.
        for (i, d) in desks.iter().enumerate() {
            let (x, y) = cell_origin(i, cols);
            let two = d.seats.len() > 1;
            if !reduced && !two && d.seats.first().is_some_and(|s| s.state == State::Working) {
                for (k, (text, dx)) in [("{ }", 128.), (">_", 156.), ("+1", 178.)].into_iter().enumerate() {
                    // 2.4 s each, 0.8 s apart, in 8 steps.
                    let p = (((t - 0.8 * k as f32) / 2.4).rem_euclid(1.0) * 8.).floor() / 8.;
                    let alpha = if p < 0.12 { p / 0.12 } else if p <= 0.8 { 1. } else { (1. - p) / 0.2 };
                    items.push(Item::PxFloat { text, x: x + dx / 3., y: y + 8. / 3. - 4. * p, alpha });
                }
            }
            let me = selected == Some(d.index);
            let on = !d.seats.is_empty();
            let (bg, fg) = if me {
                (theme::SELECTED, theme::INK)
            } else if on {
                (pal.label, pal.label_text)
            } else {
                (pal.label_empty, pal.label_empty_text)
            };
            let dots = if on { d.dots() } else { vec![theme::state_dot(State::NoSession)] };
            let pose = self.away(d, t);
            let (name, sub) = super::life::tag(d, pose);
            items.push(Item::PxTag {
                x: x + CELL_W / 2.,
                y: y + 119. / 3.,
                centred: true,
                // The pixel design keeps one style: "kite Coffee".
                text: sub.map_or(name.clone(), |s| format!("{name} {s}")),
                font: 21.,
                lh: 20.,
                pad: (7., 2., 3.),
                bg,
                fg,
                dots,
                struck: d.missing,
                min_w: 0.,
                max_chars: 28,
                lamp: d.lamp,
            });
            hits.push(Hit { kind: HitKind::Desk(d.index), shape: Shape::Rect(x + 6., y + 38., 60., 12.) });
            if !on && !d.missing {
                items.push(Item::PxPlus { x: x + 17., y: y + 8. });
                hits.push(Hit { kind: HitKind::Quick(d.index), shape: Shape::Rect(x + 17., y + 8., 14., 14.) });
            }
            for (m, seat) in d.seats.iter().enumerate() {
                // Away: drawn after every desk, where it is (life.rs).
                if pose.is_some() {
                    continue;
                }
                let ax = x + if two { [6., 38.][m] } else { 10. };
                let ay = y - 3.;
                let arrived = *self.arrived.entry(seat.id.clone()).or_insert(now);
                // Drops in from 12 art pixels up in five steps (0.4 s).
                let drop = if reduced {
                    0.
                } else {
                    let p = now.duration_since(arrived).as_secs_f32() / ARRIVE_SECONDS;
                    if p < 1. { -(12. * (1. - (p * 5.).floor() / 5.)).round() } else { 0. }
                };
                let accent = if m == 0 { d.accent } else { theme::partner_accent(d.accent) };
                let name = format!("{}_{}_{}", seat.avatar, seat.outfit, theme::state_mood(seat.state));
                if let Some(l) = self.image(ImageKey::PixelSheet { name, accent, n, lying: false }, cx) {
                    let frame = if reduced { 0 } else { (t * l.fps) as usize % l.frames.max(1) };
                    let me = Item::Image { img: l.image.clone(), frame, x: ax, y: ay + drop, w: 28., h: 34. };
                    occluders.entry(i).or_default().push(me.clone());
                    items.push(me);
                }
                let kind = if two { HitKind::Agent(d.index, m) } else { HitKind::Desk(d.index) };
                hits.push(Hit { kind, shape: Shape::Rect(ax, ay, 28., 34.) });
                if two {
                    let lit = me && active == m;
                    items.push(Item::PxTag {
                        x: ax + 14.,
                        y: ay + 33.,
                        centred: true,
                        text: (m + 1).to_string(),
                        font: 23.,
                        lh: 18.,
                        pad: (0., 0., 0.),
                        bg: if lit { theme::SELECTED } else { 0xFFFFFF },
                        fg: theme::INK,
                        dots: vec![],
                        struck: false,
                        min_w: 24.,
                        max_chars: 2,
                        lamp: None,
                    });
                    // The agents beyond the two, after agent 2's number (D41).
                    if m == 1 && !d.more.is_empty() {
                        let lit = me && active >= 2;
                        items.push(Item::PxTag {
                            x: ax + 25.,
                            y: ay + 33.,
                            centred: true,
                            text: format!("+{}", d.more.len()),
                            font: 23.,
                            lh: 18.,
                            pad: (4., 0., 0.),
                            bg: if lit { theme::SELECTED } else { 0xFFFFFF },
                            fg: theme::INK,
                            dots: vec![],
                            struck: false,
                            min_w: 24.,
                            max_chars: 3,
                            lamp: None,
                        });
                        hits.push(Hit { kind: HitKind::Agent(d.index, 2), shape: Shape::Rect(ax + 20., ay + 33., 10., 7.) });
                    }
                }
                if let Some((text, bg)) = pixel_bubble(seat.state) {
                    let needs = seat.state == State::NeedsYou;
                    let dx = if two { [-16., 70.][m] } else if needs { 76. } else { 106. };
                    let text = if two { if needs { "?" } else { "!" } } else { text };
                    let hop = if !reduced && (t / 0.8).fract() >= 0.5 { -1. } else { 0. };
                    items.push(Item::PxTag {
                        x: ax + dx / 3.,
                        y: ay + 3. + hop,
                        centred: false,
                        text: text.into(),
                        font: 24.,
                        lh: 20.,
                        pad: (9., 2., 4.),
                        bg,
                        fg: theme::INK,
                        dots: vec![],
                        struck: false,
                        min_w: 0.,
                        max_chars: 12,
                        lamp: None,
                    });
                }
            }
        }
        self.away_px(desks, n, floor, &occluders, t, &mut items, &mut hits, cx);
        PixelScene { items, hits, layout }
    }
}

/// Pixel bubbles use the prototype's colours: `#FFB066` needs you, `#C9F07F` done.
fn pixel_bubble(state: State) -> Option<(&'static str, u32)> {
    match state {
        State::NeedsYou => Some(("Needs you", 0xFFB066)),
        State::Done => Some(("Done!", 0xC9F07F)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_follow_the_reference() {
        // compose_reference.py: 3 columns, desk i at ((i+1)%3*72, 37+(i+1)//3*50).
        assert_eq!(cell_origin(0, 3), (72., 37.));
        assert_eq!(cell_origin(1, 3), (144., 37.));
        assert_eq!(cell_origin(2, 3), (0., 87.));
    }

    #[test]
    fn auto_columns_show_the_room_biggest() {
        // Five desks and the coffee corner in a tall half-tile: 2 × 3, no free cell.
        let l = layout(5, None, 860., 900., 1.);
        assert_eq!((l.cols, l.rows), (2, 3));
        let l = layout(12, None, 860., 720., 1.);
        assert_eq!(l.cols, 4);
        assert_eq!(l.s, l.n as f32);
    }

    #[test]
    fn scale_is_whole_device_pixels() {
        for sf in [1.0, 1.25, 1.5, 2.0] {
            let l = layout(8, None, 900., 800., sf);
            assert_eq!(l.n as f32, l.s * sf);
            assert!(l.n >= 1);
        }
        // Capped at 5/3 room scale: 5 device pixels per art pixel at 1×.
        assert!(layout(1, Some(2), 3000., 3000., 1.).n <= 5);
    }

    #[test]
    fn set_columns_are_kept() {
        assert_eq!(layout(12, Some(3), 860., 400., 1.).cols, 3);
        assert_eq!(layout(12, Some(5), 860., 400., 1.).rows, 3);
    }
}
