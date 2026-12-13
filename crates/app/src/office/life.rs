//! Office life (E9) on screen: where away agents walk and stand, what they
//! hold and what they say. Who goes where and when is `codes_hq_model::life`.
//!
//! Agents walk the lanes between the desk floors, never across a desk
//! (RENDERING.md "Office life"). On the way there they use the `rest`
//! picture (hands empty); the idle picture, which holds a mug, only once
//! they have their coffee. Props and bubbles are drawn, not part of the
//! sprites, and the label stays at the desk.

use super::geom::{P, Room, at, desk_origin};
use super::pixel::{self, CELL_H, CELL_W, ROWS_TOP};
use super::{DeskInfo, Hit, HitKind, Item, OfficeView, Shape};
use crate::assets::{ImageKey, LYING_SIDE};
use crate::theme;
use codes_hq_model::State;
use codes_hq_model::life::{Activity, Lives, Pose, Roamer, Spot, WALK};
use gpui::Context;
use std::collections::HashMap;
use std::ops::RangeInclusive;

/// Walking speed: room units a second in 3D, art pixels in pixel.
const SPEED_3D: f32 = 3.0;
const SPEED_PX: f32 = 65.0;
/// Even the shortest trip takes this long.
const MIN_WALK: f64 = 1.0;
/// 3D lanes run this far past each cell's edge: rugs start at +0.5, so
/// the lane is the middle of the gap between two rugs.
const LANE: f32 = 0.225;

/// What a walker can pass behind, per desk (its place in the floor's list):
/// the desk picture, its lamp and its seated agents. `scene` keeps copies
/// so they can be drawn again over the walker.
pub(super) type Occluders = HashMap<usize, Vec<Item>>;

/// The floor as routes see it.
pub(super) enum Floor {
    /// 3D: the room, its free cell and each roamer's desk cell.
    Iso { room: Room, free: Option<(u32, u32)>, desks: HashMap<String, (u32, u32)> },
    /// Pixel: the columns, the lounge cell (as a desk index) and each
    /// roamer's desk index.
    Px { cols: u32, lounge: Option<usize>, desks: HashMap<String, usize> },
}

/// Those who may roam: a desk with one agent, whose folder exists.
fn roamers(desks: &[DeskInfo]) -> Vec<Roamer> {
    desks
        .iter()
        .filter(|d| d.seats.len() == 1 && !d.missing)
        .map(|d| Roamer { id: d.seats[0].id.clone(), idle: d.seats[0].state == State::Idle })
        .collect()
}

/// The ids of the roamers, with where their desk is.
pub(super) fn desk_ids<T: Copy>(desks: &[DeskInfo], place: impl Fn(usize) -> T) -> HashMap<String, T> {
    desks.iter().enumerate().filter(|(_, d)| d.seats.len() == 1).map(|(i, d)| (d.seats[0].id.clone(), place(i))).collect()
}

/// What this office can offer now. A chat and a game need the free cell;
/// the pixel office has no plants, and its lounge holds a chat or a game,
/// not both.
fn allowed(free_cell: bool, pixel: bool, lives: &Lives) -> Vec<Activity> {
    let mut a = vec![Activity::Coffee, Activity::Nap];
    if free_cell {
        if !pixel || !lives.busy(Activity::Game) {
            a.push(Activity::Chat);
        }
        if !pixel || !lives.busy(Activity::Chat) {
            a.push(Activity::Game);
        }
    }
    if !pixel {
        a.push(Activity::Water);
    }
    a
}

/// The desk label while its agent is away: the name, and the activity
/// ("kite", "Coffee").
pub(super) fn tag(d: &DeskInfo, pose: Option<Pose>) -> (String, Option<&'static str>) {
    (d.name.clone(), pose.map(|p| p.spot.0.label()))
}

impl OfficeView {
    /// Moves everyone along to `t`. `on` is false with reduced motion or
    /// `life = false`: nobody roams.
    pub(super) fn update_life(&mut self, desks: &[DeskInfo], floor: &Floor, on: bool, t: f32) {
        if !on {
            self.lives = Lives::default();
            return;
        }
        let (free, pixel) = match floor {
            Floor::Iso { free, .. } => (free.is_some(), false),
            Floor::Px { lounge, .. } => (lounge.is_some(), true),
        };
        let allowed = allowed(free, pixel, &self.lives);
        let walk = |id: &str, spot: Spot| {
            floor.route(id, spot).map_or(WALK, |r| (length(&r) / floor.speed()) as f64).max(MIN_WALK)
        };
        self.lives.update(t as f64, &roamers(desks), &allowed, &walk);
    }

    /// The pose of the one agent at `d`, if it is away.
    pub(super) fn away(&self, d: &DeskInfo, t: f32) -> Option<Pose> {
        if d.seats.len() != 1 {
            return None;
        }
        self.lives.pose(&d.seats[0].id, t as f64)
    }
}

fn doing(p: &Pose) -> bool {
    !p.returning && p.frac >= 1.0
}

fn walking(p: &Pose) -> bool {
    p.frac > 0. && p.frac < 1.
}

/// Which picture: the idle one holds a mug, so only once they have their
/// coffee (at Coffee or a chat); otherwise hands empty. A nap lies down.
fn sheet(p: &Pose) -> (&'static str, bool) {
    let cup = matches!(p.spot.0, Activity::Coffee | Activity::Chat) && p.reached;
    (if cup { "idle" } else { "rest" }, p.spot.0 == Activity::Nap && doing(p))
}

/// The 3D picture: eyes open while walking, sipping or chatting; closed
/// only when lying on the couch.
fn sheet_3d(p: &Pose) -> (&'static str, bool) {
    match sheet(p) {
        (m, true) => (m, true),
        ("idle", false) => ("sip", false),
        (_, false) => ("walk", false),
    }
}

/// The chat bubble of side `side` (0 or 1): on, fading, off, fading; the
/// two take turns (design: `chat` 2.6 s).
fn chat_alpha(t: f32, side: u8) -> f32 {
    let p = (t / 2.6 + side as f32 * 0.5).fract();
    match p {
        p if p < 0.45 => 1.,
        p if p < 0.55 => 1. - (p - 0.45) / 0.1,
        p if p < 0.95 => 0.,
        p => (p - 0.95) / 0.05,
    }
}

/// The sleeper's "z z z": floats up 8 and fades in and out (design: `nudgeZ` 2.4 s).
fn zzz_wave(t: f32) -> (f32, f32) {
    let w = 0.5 - 0.5 * (t / 2.4 * std::f32::consts::TAU).cos();
    (-8. * w, 0.5 + 0.5 * w)
}

// ---- routes ----

/// The lane a spot is entered from: a row lane (walking in along y) or a
/// column lane (along x).
#[derive(Clone, Copy, Debug)]
enum Entry {
    Row(u32),
    Col(u32),
}

/// From `start` (feet at the desk) to `to`, only along lanes: out to the
/// row lane in front of the desk (`ka`), along it to a column lane, along
/// that to the lane the spot is entered from, then in. `row` and `col` give
/// the lanes' positions; `inner` are the column lanes between desks (the
/// ones by the walls are too tight for a whole agent).
fn route(
    start: (f32, f32),
    ka: u32,
    entry: Entry,
    to: (f32, f32),
    row: &dyn Fn(u32) -> f32,
    col: &dyn Fn(u32) -> f32,
    inner: RangeInclusive<u32>,
) -> Vec<(f32, f32)> {
    let ya = row(ka);
    let mut pts = vec![start, (start.0, ya)];
    match entry {
        Entry::Col(k) => {
            pts.push((col(k), ya));
            pts.push((col(k), to.1));
        }
        Entry::Row(kb) => {
            if kb != ka {
                // The column lane that adds least to the way; nearer the start on a tie.
                let cost = |x: f32| (x - start.0).abs() + (to.0 - x).abs() + 0.001 * (x - start.0).abs();
                let x = inner.map(col).min_by(|a, b| cost(*a).total_cmp(&cost(*b))).unwrap_or(start.0);
                pts.push((x, ya));
                pts.push((x, row(kb)));
            }
            pts.push((to.0, row(kb)));
        }
    }
    pts.push(to);
    pts.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3);
    pts
}

fn length(r: &[(f32, f32)]) -> f32 {
    r.windows(2).map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt()).sum()
}

/// The point `frac` (0–1) of the way along `r`.
fn point_at(r: &[(f32, f32)], frac: f32) -> (f32, f32) {
    let mut left = length(r) * frac.clamp(0., 1.);
    for w in r.windows(2) {
        let l = ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt();
        if left <= l && l > 0. {
            let k = left / l;
            return (w[0].0 + (w[1].0 - w[0].0) * k, w[0].1 + (w[1].1 - w[0].1) * k);
        }
        left -= l;
    }
    *r.last().unwrap_or(&(0., 0.))
}

fn lane_3d(k: u32) -> f32 {
    k as f32 * P + LANE
}

/// Pixel: feet in the gap under row `k - 1` (the rug ends at +45, the
/// next starts at +57), and on the line between columns.
fn row_px(k: u32) -> f32 {
    ROWS_TOP + k as f32 * CELL_H + 1.
}

fn col_px(k: u32) -> f32 {
    k as f32 * CELL_W
}

/// The pixel agent's box is 28 × 34; its feet are at (14, 31) in it.
const PX_FEET: (f32, f32) = (14., 31.);

impl Floor {
    fn speed(&self) -> f32 {
        match self {
            Floor::Iso { .. } => SPEED_3D,
            Floor::Px { .. } => SPEED_PX,
        }
    }

    /// The way from `id`'s desk to `spot`: room points in 3D, feet in art
    /// pixels in pixel. None when the floor has no such spot.
    fn route(&self, id: &str, spot: Spot) -> Option<Vec<(f32, f32)>> {
        let Spot(activity, n) = spot;
        match self {
            Floor::Iso { room, free, desks } => {
                let c = *desks.get(id)?;
                let o = desk_origin(c);
                let to = spot_room(spot, room, *free)?;
                let entry = match activity {
                    Activity::Coffee => Entry::Col(1),
                    Activity::Nap => Entry::Row(1),
                    Activity::Water if n == 0 => Entry::Col(room.cols),
                    Activity::Water => Entry::Row(room.rows),
                    Activity::Chat | Activity::Game => Entry::Row((*free)?.1 + 1),
                };
                Some(route((o.0 + 0.95, o.1 + 1.78), c.1 + 1, entry, to, &lane_3d, &lane_3d, 1..=room.cols - 1))
            }
            Floor::Px { cols, lounge, desks } => {
                let i = *desks.get(id)?;
                let (x, y) = pixel::cell_origin(i, *cols);
                let r = ((i + 1) / *cols as usize) as u32;
                let b = spot_px(spot, *cols, *lounge)?;
                let to = (b.0 + PX_FEET.0, b.1 + PX_FEET.1);
                let entry = match activity {
                    Activity::Coffee => Entry::Col(1),
                    Activity::Nap => Entry::Row(1),
                    Activity::Chat | Activity::Game => Entry::Row((((*lounge)? + 1) / *cols as usize) as u32 + 1),
                    Activity::Water => return None,
                };
                Some(route((x + 10. + PX_FEET.0, y - 3. + PX_FEET.1), r + 1, entry, to, &row_px, &col_px, 1..=cols - 1))
            }
        }
    }
}

// ---- props: tiny pictures, one letter per square ----

const CAN: &[&str] = &["..kkk.....", ".k...k..bb", "kttttkk.b.", "kttttttk..", "kttttk....", ".kkkk....."];
const CONSOLE: &[&str] = &["kkkkkkk", "ksssssk", "ksssssk", "kkrkbkk", "kkkkkkk"];

/// The squares of `art` as rectangles, one item per colour. `unit` is the
/// size of a square, in the scene's units.
fn bitmap(art: &[&str], x: f32, y: f32, unit: f32, t: f32) -> Vec<Item> {
    let screen = if ((t * 2.5) as u32).is_multiple_of(2) { 0x7CE0FF } else { 0xFFD36B };
    let colours = [('k', theme::INK), ('t', 0x2DC4CA), ('b', 0x4E90FF), ('r', 0xFF6B6B), ('s', screen)];
    colours
        .iter()
        .filter_map(|&(ch, color)| {
            let rects: Vec<_> = art
                .iter()
                .enumerate()
                .flat_map(|(r, row)| row.chars().enumerate().filter(move |(_, c)| *c == ch).map(move |(c, _)| (c, r)))
                .map(|(c, r)| (x + c as f32 * unit, y + r as f32 * unit, unit, unit))
                .collect();
            (!rects.is_empty()).then_some(Item::Rects { rects, color, alpha: 1.0 })
        })
        .collect()
}

fn overlap(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

// ---- 3D ----

/// Where on the floor a spot is, as a room point. `free` is the empty cell
/// (chat and game happen there).
fn spot_room(spot: Spot, room: &Room, free: Option<(u32, u32)>) -> Option<(f32, f32)> {
    let Spot(activity, n) = spot;
    let n = n as usize;
    Some(match activity {
        Activity::Coffee => [(2.15, 1.25), (2.15, 2.05)][n.min(1)],
        Activity::Nap => (1.16, 2.66),
        Activity::Water => [(room.nx - 0.45, 1.9), (1.9, room.ny - 0.45)][n.min(1)],
        Activity::Chat => {
            // Facing each other across the free cell's front corner (design).
            let o = desk_origin(free?);
            [(o.0 + 1.6, o.1 + 2.9), (o.0 + 2.8, o.1 + 1.7)][n.min(1)]
        }
        Activity::Game => {
            let o = desk_origin(free?);
            [(o.0 + 0.9, o.1 + 1.0), (o.0 + 2.1, o.1 + 1.0)][n.min(1)]
        }
    })
}

/// Whether the desk with origin `o` stands in front of room point `q`:
/// further along x while overlapping in y, or the other way round.
fn in_front_3d(q: (f32, f32), o: (f32, f32)) -> bool {
    let (x0, x1, y0, y1) = (o.0 + 0.2, o.0 + 2.7, o.1 + 0.2, o.1 + 2.7);
    (q.0 < x0 && q.1 < y1) || (q.1 < y0 && q.0 < x1)
}

impl OfficeView {
    /// The agents that are away from their desks, back to front, with
    /// their props and bubbles. They come after every seated agent; a
    /// walker that passes behind a desk gets that desk (and whoever sits
    /// there) drawn again over it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn away_3d(
        &mut self,
        desks: &[DeskInfo],
        order: &[(usize, (u32, u32))],
        floor: &Floor,
        occluders: &Occluders,
        t: f32,
        items: &mut Vec<Item>,
        hits: &mut Vec<Hit>,
        cx: &mut Context<Self>,
    ) {
        let mut list = Vec::new();
        for &(i, _) in order {
            let d = &desks[i];
            let Some(pose) = self.away(d, t) else { continue };
            let Some(r) = floor.route(&d.seats[0].id, pose.spot) else { continue };
            let q = point_at(&r, pose.frac);
            list.push((q.0 + q.1, i, pose, q));
        }
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut tops = Vec::new();
        for (_, i, pose, q) in list {
            let d = &desks[i];
            let foot = at(q.0, q.1, 0.);
            let seat = &d.seats[0];
            let hop = if walking(&pose) { -4. * (t * 9.).sin().abs() } else { 0. };
            let (mood, lying) = sheet_3d(&pose);
            let name = format!("{}_{}_{mood}", seat.avatar, seat.outfit);
            if let Some(l) = self.image(ImageKey::Sheet { name, accent: d.accent, lying }, cx) {
                let frame = (t * l.fps) as usize % l.frames.max(1);
                if lying {
                    // The picture's centre sits 57.5 above the feet; the canvas is square around it.
                    let side = LYING_SIDE as f32 / 2.;
                    let (mx, my) = (foot.0, foot.1 - 57.5 - 14.);
                    items.push(Item::Image { img: l.image.clone(), frame, x: mx - side / 2., y: my - side / 2., w: side, h: side });
                } else {
                    items.push(Item::Image { img: l.image.clone(), frame, x: foot.0 - 50., y: foot.1 - 120. + hop, w: 100., h: 125. });
                }
            }
            hits.push(Hit { kind: HitKind::Desk(d.index), shape: Shape::Rect(foot.0 - 50., foot.1 - 108., 100., 108.) });
            if walking(&pose) {
                let me = (foot.0 - 50., foot.1 - 125., 100., 125.);
                for &(j, c) in order {
                    let o = desk_origin(c);
                    let s = at(o.0, o.1, 0.);
                    if j != i && in_front_3d(q, o) && overlap(me, (s.0 - 140., s.1 - 70., 290., 240.)) {
                        items.extend(occluders.get(&j).into_iter().flatten().cloned());
                    }
                }
            }
            if !doing(&pose) {
                continue;
            }
            match pose.spot.0 {
                // Coffee: the picture holds the mug.
                Activity::Coffee => {}
                Activity::Water => items.extend(bitmap(CAN, foot.0 + 6., foot.1 - 72., 3., t)),
                Activity::Game => items.extend(bitmap(CONSOLE, foot.0 - 11., foot.1 - 62., 3., t)),
                Activity::Nap => {
                    let (dy, alpha) = zzz_wave(t);
                    tops.push(Item::Zzz { x: foot.0 - 40., y: foot.1 - 150. + dy, size: 20., alpha, pixel: false });
                }
                Activity::Chat => {
                    let alpha = chat_alpha(t, pose.spot.1);
                    tops.push(Item::Chat { x: foot.0 - 20., y: foot.1 - 140., w: 40., h: 24., alpha });
                }
            }
        }
        items.extend(tops);
    }
}

// ---- pixel ----

/// Top-left of the agent's 28 × 34 box at a spot, in art pixels. The nap
/// is given as the standing box that has the same centre as the lying one.
/// `lounge` is the empty cell kept for chats and games.
fn spot_px(spot: Spot, cols: u32, lounge: Option<usize>) -> Option<(f32, f32)> {
    let Spot(activity, n) = spot;
    let n = n as usize;
    Some(match activity {
        Activity::Coffee => [(28., 22.), (46., 22.)][n.min(1)],
        Activity::Nap => (11., 61.),
        // The lounge holds a chat or a game, never both (`allowed`).
        Activity::Chat | Activity::Game => {
            let (fx, fy) = pixel::cell_origin(lounge?, cols);
            [(fx + 4., fy + 4.), (fx + 38., fy + 4.)][n.min(1)]
        }
        // The pixel office has no plants.
        Activity::Water => return None,
    })
}

impl OfficeView {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn away_px(
        &mut self,
        desks: &[DeskInfo],
        n: u32,
        floor: &Floor,
        occluders: &Occluders,
        t: f32,
        items: &mut Vec<Item>,
        hits: &mut Vec<Hit>,
        cx: &mut Context<Self>,
    ) {
        let Floor::Px { cols, .. } = floor else { return };
        let mut list = Vec::new();
        for (i, d) in desks.iter().enumerate() {
            let Some(pose) = self.away(d, t) else { continue };
            let Some(r) = floor.route(&d.seats[0].id, pose.spot) else { continue };
            let f = point_at(&r, pose.frac);
            // Whole art pixels, so the picture stays sharp.
            let b = ((f.0 - PX_FEET.0).round(), (f.1 - PX_FEET.1).round());
            list.push((f.1, i, pose, b));
        }
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut tops = Vec::new();
        for (feet, i, pose, (ax, ay)) in list {
            let d = &desks[i];
            let seat = &d.seats[0];
            let hop = if walking(&pose) && (t * 9.).sin() > 0. { -1. } else { 0. };
            let (mood, lying) = sheet(&pose);
            let name = format!("{}_{}_{mood}", seat.avatar, seat.outfit);
            if let Some(l) = self.image(ImageKey::PixelSheet { name, accent: d.accent, n, lying }, cx) {
                let frame = (t * l.fps) as usize % l.frames.max(1);
                if lying {
                    items.push(Item::Image { img: l.image.clone(), frame, x: ax - 3., y: ay + 3., w: 34., h: 28. });
                } else {
                    items.push(Item::Image { img: l.image.clone(), frame, x: ax, y: ay + hop, w: 28., h: 34. });
                }
            }
            hits.push(Hit { kind: HitKind::Desk(d.index), shape: Shape::Rect(ax, ay, 28., 34.) });
            if walking(&pose) {
                // Desks whose front is nearer than the walker's feet stand in front of it.
                for j in 0..desks.len() {
                    let (x, y) = pixel::cell_origin(j, *cols);
                    if j != i && y + 38. > feet && overlap((ax, ay, 28., 34.), (x + 4., y + 7., 64., 43.)) {
                        items.extend(occluders.get(&j).into_iter().flatten().cloned());
                    }
                }
            }
            if !doing(&pose) {
                continue;
            }
            match pose.spot.0 {
                Activity::Coffee | Activity::Water => {}
                Activity::Game => items.extend(bitmap(CONSOLE, ax + 10., ay + 21., 1., t)),
                Activity::Nap => {
                    // Steps, like everything in the pixel room.
                    let (dy, alpha) = zzz_wave(t);
                    tops.push(Item::Zzz { x: ax + 1., y: ay - 2. + (dy / 3.).round(), size: 20. / 3., alpha, pixel: true });
                }
                Activity::Chat => {
                    let alpha = chat_alpha(t, pose.spot.1);
                    tops.push(Item::Chat { x: ax - 2., y: ay - 4., w: 40. / 3., h: 8., alpha });
                }
            }
        }
        items.extend(tops);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Cell = (u32, u32);

    fn iso(desks: usize, cols: u32, rows: u32) -> (Room, Option<Cell>, Vec<Cell>) {
        let room = Room::new(desks, 0);
        assert_eq!((room.cols, room.rows), (cols, rows));
        let free = (desks + 1 < (cols * rows) as usize).then(|| super::super::geom::cell(desks, cols));
        (room, free, (0..desks).map(|i| super::super::geom::cell(i, cols)).collect())
    }

    /// Whether segment a–b passes over the rug of the desk at `o` (shrunk a
    /// little: lanes touch nothing).
    fn crosses_rug(a: (f32, f32), b: (f32, f32), o: (f32, f32)) -> bool {
        let (x0, x1, y0, y1) = (o.0 + 0.1, o.0 + 2.75, o.1 + 0.1, o.1 + 2.75);
        (0..=40).any(|k| {
            let s = k as f32 / 40.;
            let p = (a.0 + (b.0 - a.0) * s, a.1 + (b.1 - a.1) * s);
            p.0 > x0 && p.0 < x1 && p.1 > y0 && p.1 < y1
        })
    }

    fn all_spots() -> Vec<Spot> {
        [Activity::Coffee, Activity::Nap, Activity::Chat, Activity::Water, Activity::Game]
            .iter()
            .flat_map(|&a| (0..a.spots()).map(move |n| Spot(a, n)))
            .collect()
    }

    #[test]
    fn routes_turn_only_on_lanes_and_never_cross_another_desk() {
        for (n, cols, rows) in [(2, 2, 2), (4, 3, 2), (7, 3, 3), (10, 4, 3)] {
            let (room, free, cells) = iso(n, cols, rows);
            let desks: HashMap<String, (u32, u32)> = cells.iter().enumerate().map(|(i, c)| (format!("a{i}"), *c)).collect();
            let floor = Floor::Iso { room, free, desks };
            for i in 0..cells.len() {
                for spot in all_spots() {
                    let Some(r) = floor.route(&format!("a{i}"), spot) else { continue };
                    // Every leg runs along x or along y.
                    for w in r.windows(2) {
                        assert!((w[0].0 - w[1].0).abs() < 1e-3 || (w[0].1 - w[1].1).abs() < 1e-3, "{spot:?} {r:?}");
                    }
                    // The corners in between lie on a lane.
                    let on_lane = |v: f32| (0..=4).any(|k| (v - lane_3d(k)).abs() < 1e-3);
                    for p in &r[1..r.len() - 1] {
                        assert!(on_lane(p.0) || on_lane(p.1), "{spot:?} {p:?} {r:?}");
                    }
                    // Past its own desk floor, the way crosses no desk floor.
                    for (j, &o) in cells.iter().enumerate() {
                        let legs = if j == i { &r[1..] } else { &r[..] };
                        for w in legs.windows(2) {
                            assert!(!crosses_rug(w[0], w[1], desk_origin(o)), "desk {i} {spot:?} crosses desk {j}: {r:?}");
                        }
                    }
                    assert_eq!(*r.last().unwrap(), spot_room(spot, &room, free).unwrap());
                }
            }
        }
    }

    #[test]
    fn pixel_routes_stay_in_the_gaps() {
        let cols = 3;
        let desks: HashMap<String, usize> = (0..6).map(|i| (format!("a{i}"), i)).collect();
        let floor = Floor::Px { cols, lounge: Some(6), desks };
        for i in 0..6 {
            for spot in all_spots() {
                let Some(r) = floor.route(&format!("a{i}"), spot) else { continue };
                for w in r.windows(2) {
                    assert!(w[0].0 == w[1].0 || w[0].1 == w[1].1, "{spot:?} {r:?}");
                }
                // Feet never stand on another desk's floor (x 4–68, y 7–45 of a cell).
                for (j, _) in (0..6).enumerate().filter(|(j, _)| *j != i) {
                    let (x, y) = pixel::cell_origin(j, cols);
                    for w in r.windows(2) {
                        for k in 0..=40 {
                            let s = k as f32 / 40.;
                            let p = (w[0].0 + (w[1].0 - w[0].0) * s, w[0].1 + (w[1].1 - w[0].1) * s);
                            assert!(!(p.0 > x + 4. && p.0 < x + 68. && p.1 > y + 7. && p.1 < y + 45.), "{i} {spot:?} on desk {j}: {r:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_far_spot_is_a_longer_walk() {
        let (room, free, cells) = iso(10, 4, 3);
        let desks: HashMap<String, (u32, u32)> = cells.iter().enumerate().map(|(i, c)| (format!("a{i}"), *c)).collect();
        let floor = Floor::Iso { room, free, desks };
        let near = length(&floor.route("a0", Spot(Activity::Coffee, 0)).unwrap());
        let far = length(&floor.route("a9", Spot(Activity::Coffee, 0)).unwrap());
        assert!(far > near * 2., "{near} {far}");
    }

    #[test]
    fn point_at_walks_the_corners() {
        let r = [(0., 0.), (2., 0.), (2., 2.)];
        assert_eq!(point_at(&r, 0.), (0., 0.));
        assert_eq!(point_at(&r, 0.5), (2., 0.));
        assert_eq!(point_at(&r, 0.75), (2., 1.));
        assert_eq!(point_at(&r, 1.), (2., 2.));
    }

    #[test]
    fn the_mug_only_comes_with_the_coffee() {
        let p = |a, frac: f32, returning, reached| Pose { spot: Spot(a, 0), frac, returning, reached };
        assert_eq!(sheet(&p(Activity::Coffee, 0.5, false, false)), ("rest", false));
        assert_eq!(sheet(&p(Activity::Coffee, 1., false, true)), ("idle", false));
        assert_eq!(sheet(&p(Activity::Coffee, 0.5, true, true)), ("idle", false));
        assert_eq!(sheet(&p(Activity::Nap, 1., false, true)), ("rest", true));
        assert_eq!(sheet(&p(Activity::Nap, 0.5, true, true)), ("rest", false));
        assert_eq!(sheet(&p(Activity::Water, 1., false, true)), ("rest", false));
        assert_eq!(sheet_3d(&p(Activity::Nap, 1., false, true)), ("rest", true));
        assert_eq!(sheet_3d(&p(Activity::Nap, 0.5, false, true)), ("walk", false));
        assert_eq!(sheet_3d(&p(Activity::Coffee, 1., false, true)), ("sip", false));
        assert_eq!(sheet_3d(&p(Activity::Water, 1., false, true)), ("walk", false));
    }
}
