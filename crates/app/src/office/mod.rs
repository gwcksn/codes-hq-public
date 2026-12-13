//! The office, in 3D (RENDERING.md "3D room") or pixel art (`pixel`).
//! `render` builds a scene in room units from the app state; `paint`
//! scales it into the view.

mod building;
pub mod geom;
pub mod images;
mod life;
mod paint;
pub mod pixel;

use crate::assets::ImageKey;
use crate::hq::Hq;
use crate::theme;
use codes_hq_model::State;
use codes_hq_model::office::SEATS_AT_DESK;
use codes_hq_model::config::Motion;
use codes_hq_model::life::Lives;
use geom::{Room, UX, UY, agent_foot, at, cell, desk_origin, rug};
use gpui::{
    Context, CursorStyle, Entity, EventEmitter, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point,
    RenderImage, Subscription, Task, Window, canvas, div, prelude::*, px, rgb,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// One shared clock: 15 fps in 3D, 6 fps in pixel art (ARCHITECTURE.md
/// "Speed targets"; the fastest pixel animation is 5.6 fps).
const FPS_TICK: Duration = Duration::from_micros(66_667);
const PIXEL_TICK: Duration = Duration::from_micros(166_667);
const CAM_SECONDS: f32 = 0.6;
const DROP_SECONDS: f32 = 0.5;

/// What the office asks the rest of the app to do.
pub enum OfficeEvent {
    /// Select this desk (and focus its terminal).
    Pick(usize),
    /// One of two agents at a desk: open that one.
    PickAgent(usize, usize),
    /// A desk's terminal where Claude was started by hand (D36): open it.
    OpenTerm(usize, usize),
    /// The round **+** on an empty desk.
    Quick(usize),
    /// The dashed tile in a free cell: open Add projects.
    Add,
    /// "Manage floors" under the floor list, or "Move a desk" (D31).
    Floors,
}

/// Scale and centre of the painted room.
#[derive(Clone, Copy, Debug, Default)]
pub struct Cam {
    pub k: f32,
    pub fx: f32,
    pub fy: f32,
    pub origin: Point<Pixels>,
    pub w: f32,
    pub h: f32,
}

impl Cam {
    pub fn screen(self, (x, y): (f32, f32)) -> Point<Pixels> {
        Point::new(
            self.origin.x + px(self.w / 2.0 + (x - self.fx) * self.k),
            self.origin.y + px(self.h / 2.0 + (y - self.fy) * self.k),
        )
    }

    pub fn scene(self, p: Point<Pixels>) -> (f32, f32) {
        (
            (f32::from(p.x - self.origin.x) - self.w / 2.0) / self.k + self.fx,
            (f32::from(p.y - self.origin.y) - self.h / 2.0) / self.k + self.fy,
        )
    }
}

/// One thing to draw, in room screen units.
#[derive(Clone)]
pub enum Item {
    Poly(Vec<(f32, f32)>, u32),
    Outline { pts: Vec<(f32, f32)>, color: u32, alpha: f32, width: f32 },
    Image { img: Arc<RenderImage>, frame: usize, x: f32, y: f32, w: f32, h: f32 },
    /// A desk's name. `lamp`: a command at the desk runs (green) or stopped (red), D19.
    /// `sub`: what its agent is doing away from the desk (E9), lighter, after the name.
    Label { cx: f32, top: f32, text: String, sub: Option<&'static str>, bg: u32, fg: u32, dots: Vec<u32>, struck: bool, lamp: Option<u32> },
    /// The dashed "add project" tile in a free cell.
    Ghost(Vec<(f32, f32)>, (f32, f32)),
    Bubble { cx: f32, top: f32, text: &'static str, bg: u32 },
    /// The number under each of two agents, yellow when its terminal is
    /// open, or "+N" for the agents beyond the two at the desk (D41).
    Badge { cx: f32, cy: f32, text: String, on: bool },
    Plus { cx: f32, cy: f32 },
    Float { text: &'static str, x: f32, y: f32, alpha: f32 },
    /// A sleeper's "z z z", each smaller; `size` is the first z's (E9).
    Zzz { x: f32, y: f32, size: f32, alpha: f32, pixel: bool },
    /// A chatter's white pill with three dots, top-left at (`x`, `y`) (E9).
    Chat { x: f32, y: f32, w: f32, h: f32, alpha: f32 },
    /// Plain rectangles (the pixel ring).
    Rects { rects: Vec<(f32, f32, f32, f32)>, color: u32, alpha: f32 },
    /// A see-through shape: lamp light on the floor (D20).
    Fill { pts: Vec<(f32, f32)>, color: u32, alpha: f32 },
    /// A lit pendant lamp (D20): its cord from `top` down to the shade,
    /// whose bottom middle is (`x`, `y`); its light reaches down to `floor`.
    Pendant { x: f32, y: f32, top: f32, floor: f32 },
    /// A square pixel box with Jersey 10 text: labels, bubbles, badges.
    /// `font`, `lh`, `pad` (x, top, bottom) and `min_w` are in the
    /// prototype's units, 3 per art pixel; the border is 3 of them.
    PxTag {
        x: f32,
        y: f32,
        centred: bool,
        text: String,
        font: f32,
        lh: f32,
        pad: (f32, f32, f32),
        bg: u32,
        fg: u32,
        dots: Vec<u32>,
        struck: bool,
        min_w: f32,
        max_chars: usize,
        /// The desk lamp (D19), on desk name tags only.
        lamp: Option<u32>,
    },
    /// A lit pixel pendant lamp at night (D20): cord from `top`, shade bottom at (`x`, `y`).
    PxPendant { x: f32, y: f32, top: f32 },
    /// The square + on an empty pixel desk (14 art pixels, top-left).
    PxPlus { x: f32, y: f32 },
    PxFloat { text: &'static str, x: f32, y: f32, alpha: f32 },
}

#[derive(Clone, Copy)]
enum Shape {
    Rect(f32, f32, f32, f32),
    Circle(f32, f32, f32),
    Quad([(f32, f32); 4]),
}

impl Shape {
    fn contains(&self, p: (f32, f32)) -> bool {
        match *self {
            Shape::Rect(x, y, w, h) => p.0 >= x && p.0 <= x + w && p.1 >= y && p.1 <= y + h,
            Shape::Circle(x, y, r) => (p.0 - x).powi(2) + (p.1 - y).powi(2) <= r * r,
            Shape::Quad(q) => geom::inside(p, &q),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum HitKind {
    Desk(usize),
    Agent(usize, usize),
    Quick(usize),
    Add,
}

struct Hit {
    kind: HitKind,
    shape: Shape,
}

/// One agent at a desk, as the office needs it.
struct Seat {
    id: String,
    state: State,
    avatar: &'static str,
    outfit: &'static str,
}

/// What the camera points at: floor, selected desk, grid, zoomed.
type Framing = (usize, Option<usize>, (u32, u32), bool);

/// A frame to paint: items, hit areas, the room, the zoomed cell, reduced
/// motion, and the pixel layout when the office is pixel art.
struct Scene {
    items: Vec<Item>,
    hits: Vec<Hit>,
    room: Room,
    zoom_cell: Option<(u32, u32)>,
    reduced: bool,
    pixel: Option<pixel::Layout>,
}

/// One desk, as the office needs it.
struct DeskInfo {
    index: usize,
    missing: bool,
    name: String,
    state: State,
    accent: u32,
    /// The agents sitting at the desk: at most two (D7).
    seats: Vec<Seat>,
    /// The states of the agents beyond those two: the "+N" badge (D41).
    more: Vec<State>,
    /// The desk lamp's colour, when a command runs or stopped there.
    lamp: Option<u32>,
}

impl DeskInfo {
    /// One dot per agent on the label, those beyond the desk's two too.
    fn dots(&self) -> Vec<u32> {
        self.seats.iter().map(|s| s.state).chain(self.more.iter().copied()).map(theme::state_dot).collect()
    }
}

/// A 3D tile: name, origin (1×), size (1×), from `assets/manifest.json`.
struct Tile(&'static str, (f32, f32), (f32, f32));

pub struct OfficeView {
    hq: Entity<Hq>,
    start: Instant,
    zoomed: bool,
    cam: Rc<Cell<Cam>>,
    cam_from: Option<(Instant, Cam)>,
    /// What the camera last pointed at: (floor, selected, grid, zoomed).
    framing: Option<Framing>,
    hits: Rc<RefCell<Vec<Hit>>>,
    hovered: Option<HitKind>,
    arrived: HashMap<String, Instant>,
    /// Who is away from their desk, and where (E9). Only for show.
    lives: Lives,
    /// Pixel: how far the room is scrolled, in logical pixels.
    scroll: Rc<Cell<f32>>,
    /// The view's size and the display's scale factor at the last paint.
    view: Rc<Cell<(f32, f32)>>,
    scale_factor: f32,
    /// Pixel: the desk last scrolled into view.
    scrolled_to: Option<usize>,
    /// The animation clock; `None` while the window is hidden, so a hidden
    /// office does no work at all.
    _tick: Option<Task<()>>,
    /// The clock runs at the pixel rate.
    slow: Rc<Cell<bool>>,
    _observe: Subscription,
}

impl EventEmitter<OfficeEvent> for OfficeView {}

impl OfficeView {
    pub fn new(hq: Entity<Hq>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&hq, |_, _, cx| cx.notify());
        let slow = Rc::new(Cell::new(false));
        let tick = Some(Self::clock(slow.clone(), cx));
        Self {
            hq,
            start: Instant::now(),
            zoomed: false,
            cam: Rc::new(Cell::new(Cam::default())),
            cam_from: None,
            framing: None,
            hits: Rc::new(RefCell::new(Vec::new())),
            hovered: None,
            arrived: HashMap::new(),
            lives: Lives::default(),
            scroll: Rc::new(Cell::new(0.)),
            view: Rc::new(Cell::new((0., 0.))),
            scale_factor: 1.,
            scrolled_to: None,
            _tick: tick,
            slow,
            _observe: observe,
        }
    }

    /// One clock for every animation in the room; it repaints only the office.
    fn clock(slow: Rc<Cell<bool>>, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                let wait = if slow.get() { PIXEL_TICK } else { FPS_TICK };
                cx.background_executor().timer(wait).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
    }

    /// Hidden (another workspace, minimised, display asleep): stop the clock.
    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        match (visible, self._tick.is_some()) {
            (true, false) => {
                self._tick = Some(Self::clock(self.slow.clone(), cx));
                cx.notify();
            }
            (false, true) => self._tick = None,
            _ => {}
        }
    }

    pub fn set_zoom(&mut self, zoomed: bool, cx: &mut Context<Self>) {
        self.zoomed = zoomed;
        cx.notify();
    }

    /// The orange and green dots of a floor: agents there that need you
    /// or are done, most urgent first, at most four.
    fn floor_dots(hq: &crate::hq::Hq, f: usize) -> Vec<State> {
        let mut dots: Vec<State> = hq
            .floor_desks(f)
            .flat_map(|d| hq.office.desks[d].agents.iter().map(|a| hq.agent_state(&a.id)))
            .filter(|s| matches!(s, State::NeedsYou | State::Done))
            .collect();
        dots.sort_by_key(|s| std::cmp::Reverse(s.urgency()));
        dots.truncate(4);
        dots
    }

    /// A floor with no desk, in an office that has some (E11Empty).
    fn empty_floor(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let hq = self.hq.read(cx);
        let f = hq.floor.min(hq.floor_count() - 1);
        if hq.office.desks.is_empty() || hq.office.floor_len(f) > 0 {
            return None;
        }
        let name = hq.office.floors.get(f).map(|f| f.name.clone()).unwrap_or_default();
        let p = theme::pal();
        let button = |id: &'static str, label: &'static str, strong: bool| {
            div()
                .id(id)
                .h(px(36.))
                .px(px(16.))
                .flex()
                .items_center()
                .rounded(px(10.))
                .border_1()
                .border_color(rgb(if strong { p.button } else { p.edge_strong }))
                .when(strong, |d| d.bg(rgb(p.button)))
                .font_family(theme::FONT_TITLE)
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_size(px(14.))
                .text_color(rgb(if strong { p.button_text } else { p.text }))
                .cursor_pointer()
                .hover(|s| s.opacity(0.85))
                .child(label)
        };
        Some(
            div()
                .absolute()
                .bottom(px(24.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(px(30.))
                        .py(px(22.))
                        .rounded(px(20.))
                        .bg(rgb(p.card))
                        .shadow_md()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.))
                        .child(div().font_family(theme::FONT_TITLE).font_weight(gpui::FontWeight::SEMIBOLD).text_size(px(17.)).text_color(rgb(p.text)).child(format!("{name} is empty")))
                        .child(div().font_family(theme::FONT_UI).text_size(px(14.)).text_color(rgb(p.muted)).child("Add a project here, or move a desk from another floor."))
                        .child(
                            div()
                                .flex()
                                .gap(px(10.))
                                .mt(px(6.))
                                .child(button("empty-add", "Add project", true).on_click(cx.listener(|_, _, _, cx| cx.emit(OfficeEvent::Add))))
                                .child(button("empty-move", "Move a desk", false).on_click(cx.listener(|_, _, _, cx| cx.emit(OfficeEvent::Floors)))),
                        ),
                )
                .into_any_element(),
        )
    }

    fn image(&mut self, key: ImageKey, cx: &mut Context<Self>) -> Option<Arc<crate::assets::Loaded>> {
        images::get(key, cx.entity_id(), cx)
    }

    fn hit(&self, p: Point<Pixels>) -> Option<HitKind> {
        let cam = self.cam.get();
        if cam.k <= 0.0 {
            return None;
        }
        let q = cam.scene(p);
        self.hits.borrow().iter().rev().find(|h| h.shape.contains(q)).map(|h| h.kind)
    }

    fn mouse_down(&mut self, ev: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match self.hit(ev.position) {
            Some(HitKind::Quick(desk)) => cx.emit(OfficeEvent::Quick(desk)),
            // A desk whose only one is Claude in a terminal opens that terminal (D36).
            Some(HitKind::Desk(desk)) => {
                cx.emit(self.seat_event(desk, 0, cx).filter(|e| matches!(e, OfficeEvent::OpenTerm(..))).unwrap_or(OfficeEvent::Pick(desk)))
            }
            Some(HitKind::Agent(desk, m)) => {
                if let Some(ev) = self.seat_event(desk, m, cx) {
                    cx.emit(ev);
                }
            }
            Some(HitKind::Add) => cx.emit(OfficeEvent::Add),
            None => {}
        }
    }

    /// What a click on seat `m` of a desk opens: that agent, or the
    /// terminal Claude runs in (D36). Seats are `Hq::seat_ids`.
    fn seat_event(&self, desk: usize, m: usize, cx: &gpui::App) -> Option<OfficeEvent> {
        let hq = self.hq.read(cx);
        let id = hq.seat_ids(desk).into_iter().nth(m)?;
        match hq.office.find_agent(&id) {
            Some((d, a)) => Some(OfficeEvent::PickAgent(d, a)),
            None => hq.office.find_terminal(&id).map(|(d, t)| OfficeEvent::OpenTerm(d, t)),
        }
    }

    fn mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let h = self.hit(ev.position);
        if h != self.hovered {
            self.hovered = h;
            cx.notify();
        }
    }

    /// The scene for this frame and the camera target.
    fn scene(&mut self, t: f32, now: Instant, cx: &mut Context<Self>) -> Scene {
        let hq = self.hq.read(cx);
        let reduced = hq.config.motion == Motion::Reduced;
        let life = hq.office.settings.life && !reduced;
        let cap = codes_hq_model::office::MAX_DESKS_PER_FLOOR;
        let n = hq.office.desks.len();
        let selected = hq.selected.filter(|s| *s < n);
        let active = hq.active;
        let floor = hq.floor.min(hq.floor_count() - 1);
        let here: Vec<usize> = hq.floor_desks(floor).collect();
        let first = hq.floor_desks(floor).start;
        let room = Room::new(here.len(), floor);
        let default_avatar = hq.office.settings.avatar;
        let is_pixel = hq.is_pixel();
        let columns = hq.office.settings.columns;
        let desks: Vec<DeskInfo> = here
            .iter()
            .map(|&i| {
                let d = &hq.office.desks[i];
                // Agents, then Claude started by hand in a terminal (D36).
                let ids = hq.seat_ids(i);
                let more = ids
                    .iter()
                    .skip(SEATS_AT_DESK)
                    .map(|id| if d.agents.iter().any(|a| a.id == *id) { hq.agent_state(id) } else { hq.claude_in(id).unwrap_or(State::Idle) })
                    .collect();
                DeskInfo {
                    more,
                    index: i,
                    missing: hq.is_missing(i),
                    name: d.name(),
                    state: hq.desk_state(i),
                    accent: hq.accent(i),
                    lamp: hq.lamp(i),
                    seats: ids
                        .iter()
                        .take(SEATS_AT_DESK)
                        .cloned()
                        .map(|id| match d.agents.iter().position(|a| a.id == id) {
                            Some(m) => {
                                let a = &d.agents[m];
                                Seat {
                                    state: hq.agent_state(&id),
                                    avatar: hq.avatar_for(a.avatar, d.avatars.get(m).copied().flatten(), &a.account).sprite_name(),
                                    outfit: hq.config.outfit(&a.account).sprite(),
                                    id,
                                }
                            }
                            None => Seat {
                                state: hq.claude_in(&id).unwrap_or(State::Idle),
                                avatar: default_avatar.sprite_name(),
                                outfit: codes_hq_model::Outfit::Casual.sprite(),
                                id,
                            },
                        })
                        .collect(),
                }
            })
            .collect();
        if is_pixel {
            let (w, h) = self.view.get();
            // With office life on, the room keeps one more cell free: the lounge (E9).
            let layout = pixel::layout(desks.len() + life as usize, columns, w.max(1.), h.max(1.), self.scale_factor);
            let lounge = (life && desks.len() + 1 < (layout.cols * layout.rows) as usize).then_some(desks.len());
            let ground = life::Floor::Px { cols: layout.cols, lounge, desks: life::desk_ids(&desks, |i| i) };
            self.update_life(&desks, &ground, life, t);
            let p = self.pixel_scene(&desks, layout, &ground, pixel::Frame { selected, active, reduced, t, now }, cx);
            self.arrived.retain(|id, _| desks.iter().any(|d| d.seats.iter().any(|s| s.id == *id)));
            self.framing = None;
            return Scene { items: p.items, hits: p.hits, room, zoom_cell: None, reduced, pixel: Some(p.layout) };
        }
        let _ = cap;
        let free = (desks.len() + 1 < (room.cols * room.rows) as usize).then(|| cell(desks.len(), room.cols));
        let ground = life::Floor::Iso { room, free, desks: life::desk_ids(&desks, |i| cell(i, room.cols)) };
        self.update_life(&desks, &ground, life, t);
        // What a walker may pass behind, per desk: drawn again over it (life.rs).
        let mut occluders = life::Occluders::new();
        let zoom_cell = (self.zoomed && selected.is_some_and(|s| s >= first && s < first + cap))
            .then(|| cell(selected.unwrap() - first, room.cols));

        // Move the camera smoothly when what it frames changes.
        let framing = (floor, selected, (room.cols, room.rows), self.zoomed);
        if self.framing.is_some_and(|f| f != framing) && self.cam.get().k > 0.0 && !reduced {
            self.cam_from = Some((now, self.cam.get()));
        }
        self.framing = Some(framing);

        let mut items = Vec::new();
        let mut hits = Vec::new();
        let pal = theme::pal();
        let (nx, ny) = (room.nx, room.ny);
        let pts = |l: &[(f32, f32, f32)]| l.iter().map(|&(x, y, z)| at(x, y, z)).collect::<Vec<_>>();

        // Slabs of the floors below, then this floor's slab, floor and walls.
        for i in 0..room.slabs {
            let dy = (room.slabs - i) as f32 * geom::SLAB_GAP;
            let shift = |v: Vec<(f32, f32)>| v.into_iter().map(|(x, y)| (x, y + dy)).collect::<Vec<_>>();
            items.push(Item::Poly(shift(pts(&[(0., ny, 0.), (nx, ny, 0.), (nx, ny, -0.28), (0., ny, -0.28)])), pal.slab_front));
            items.push(Item::Poly(shift(pts(&[(nx, 0., 0.), (nx, ny, 0.), (nx, ny, -0.28), (nx, 0., -0.28)])), pal.slab_side));
            items.push(Item::Poly(
                shift(pts(&[(0.5, ny - 0.3, 0.33), (nx - 0.3, ny - 0.3, 0.33), (nx - 0.3, ny - 0.3, 0.1), (0.5, ny - 0.3, 0.1)])),
                pal.slab_back_below,
            ));
            items.push(Item::Poly(
                shift(pts(&[(nx - 0.3, 0.5, 0.33), (nx - 0.3, ny - 0.3, 0.33), (nx - 0.3, ny - 0.3, 0.1), (nx - 0.3, 0.5, 0.1)])),
                pal.slab_side_below,
            ));
        }
        let h = geom::WALL_H;
        items.push(Item::Poly(pts(&[(0., ny, 0.), (nx, ny, 0.), (nx, ny, -0.28), (0., ny, -0.28)]), pal.slab_front));
        items.push(Item::Poly(pts(&[(nx, 0., 0.), (nx, ny, 0.), (nx, ny, -0.28), (nx, 0., -0.28)]), pal.slab_side));
        items.push(Item::Poly(pts(&[(0., 0., 0.), (nx, 0., 0.), (nx, ny, 0.), (0., ny, 0.)]), pal.floor));
        items.push(Item::Poly(pts(&[(0., 0., 0.), (0., ny, 0.), (0., ny, h), (0., 0., h)]), pal.wall_left));
        items.push(Item::Poly(pts(&[(0., 0., 0.), (nx, 0., 0.), (nx, 0., h), (0., 0., h)]), pal.wall_back));
        let trim = pts(&[(0., 0., h), (0., ny, h), (-0.18, ny, h), (-0.18, -0.18, h), (nx, -0.18, h), (nx, 0., h)]);
        items.push(Item::Poly(trim.clone(), pal.trim));
        items.push(Item::Outline { pts: trim, color: pal.trim_line, alpha: 1.0, width: 1.0 });

        // Wall art and furniture: tiles at 2× with their origin in 1× units.
        let mut tile = |this: &mut Self, name: &str, at_pt: (f32, f32), cx: &mut Context<Self>| {
            let (origin, size) = TILES.iter().find(|t| t.0 == name).map(|t| (t.1, t.2)).unwrap_or(((0., 0.), (0., 0.)));
            // The window shows the sky of the look (D20).
            let key = if name == "window" {
                ImageKey::Window { night: pal.night }
            } else {
                ImageKey::Tile { name: name.into(), tints: vec![] }
            };
            if let Some(l) = this.image(key, cx) {
                items.push(Item::Image {
                    img: l.image.clone(),
                    frame: 0,
                    x: at_pt.0 - origin.0,
                    y: at_pt.1 - origin.1,
                    w: size.0,
                    h: size.1,
                });
            }
        };
        for i in 0..room.rows.saturating_sub(1) {
            let i = i as f32;
            tile(self, "window", (-i * geom::P * UX, i * geom::P * UY), cx);
        }
        tile(self, "wave_screen", (0., 0.), cx);
        if room.cols >= 3 {
            tile(self, "sticky_notes", (0., 0.), cx);
        }
        if room.cols >= 4 {
            tile(self, "picture", (0., 0.), cx);
        }
        tile(self, "coffee_corner", (0., 0.), cx);
        tile(self, "plant", at(nx - 0.5, 0.5, 0.), cx);
        tile(self, "plant", at(0.5, ny - 0.5, 0.), cx);

        // Desk floors, then desks back to front.
        let mut order: Vec<(usize, (u32, u32))> = (0..desks.len()).map(|i| (i, cell(i, room.cols))).collect();
        order.sort_by_key(|(_, c)| c.0 + c.1);
        for &(i, c) in &order {
            let d = &desks[i];
            let o = desk_origin(c);
            let r = rug(o);
            items.push(Item::Poly(r.to_vec(), theme::rug(d.state)));
            // Night: the pendant over the desk lights a warm pool on the rug.
            if pal.night {
                for (radius, alpha) in [(1.45, 0.10), (1.1, 0.12), (0.75, 0.14)] {
                    items.push(Item::Fill { pts: floor_ellipse(lamp_spot(o), radius), color: theme::LAMP_LIGHT, alpha });
                }
            }
            if selected == Some(d.index) {
                items.push(Item::Outline { pts: r.to_vec(), color: pal.text, alpha: 1.0, width: 4.0 });
            } else if matches!(self.hovered, Some(HitKind::Desk(h) | HitKind::Quick(h) | HitKind::Agent(h, _)) if h == d.index) {
                items.push(Item::Outline { pts: r.to_vec(), color: pal.text, alpha: 0.3, width: 3.0 });
            }
            hits.push(Hit { kind: HitKind::Desk(d.index), shape: Shape::Quad(r) });
        }
        // A free cell gets the dashed "add project" tile (SPEC §10), unless
        // office life uses it for chats (E9; Add project is in the header).
        if n > 0 && !life && here.len() < cap && here.len() + 1 < (room.cols * room.rows) as usize {
            let o = desk_origin(cell(here.len(), room.cols));
            let shape = [at(o.0 + 0.3, o.1 + 0.3, 0.), at(o.0 + 2.55, o.1 + 0.3, 0.), at(o.0 + 2.55, o.1 + 2.55, 0.), at(o.0 + 0.3, o.1 + 2.55, 0.)];
            let centre = at(o.0 + 1.425, o.1 + 1.425, 0.);
            items.push(Item::Ghost(shape.to_vec(), centre));
            hits.push(Hit { kind: HitKind::Add, shape: Shape::Quad(shape) });
        }
        for &(i, c) in &order {
            let d = &desks[i];
            let o = at(desk_origin(c).0, desk_origin(c).1, 0.);
            let key = ImageKey::Tile {
                name: format!("desk{}", d.index % 3),
                tints: vec![("desk_chair_tint", d.accent), ("desk_screen_tint", theme::state_screen(d.state))],
            };
            if let Some(l) = self.image(key, cx) {
                let tile = Item::Image { img: l.image.clone(), frame: 0, x: o.0 - 140., y: o.1 - 70., w: 290., h: 240. };
                occluders.entry(i).or_default().push(tile.clone());
                items.push(tile);
            }
        }

        // Night: the pendant lamps, under every agent so they never hide a face.
        if pal.night {
            for &(i, c) in &order {
                let (sx, sy) = lamp_spot(desk_origin(c));
                let (x, y) = at(sx, sy, PENDANT_Z);
                let lamp = Item::Pendant { x, y, top: at(sx, sy, PENDANT_Z + 1.6).1, floor: at(sx, sy, 0.).1 };
                occluders.entry(i).or_default().push(lamp.clone());
                items.push(lamp);
            }
        }

        // Agents, back to front.
        let mut overlays = Vec::new();
        for &(i, c) in &order {
            let d = &desks[i];
            let foot = agent_foot(desk_origin(c));
            let two = d.seats.len() > 1;
            let pose = self.away(d, t);
            for (m, seat) in d.seats.iter().enumerate() {
                // Away: drawn later, where it is (life.rs).
                if pose.is_some() {
                    continue;
                }
                // The agent's box: 100 wide (94 for two), feet at the sprite's (100, 240).
                let (bx, by, size) = if two {
                    let (x, y) = [(-88., -112.), (20., -58.)][m];
                    (foot.0 + x, foot.1 + y, 94.)
                } else {
                    (foot.0 - 50., foot.1 - 108., 100.)
                };
                let s = size / 200.;
                let (sx, sy) = (bx, by - 12. * size / 100.);
                let arrived = *self.arrived.entry(seat.id.clone()).or_insert(now);
                let drop = if reduced {
                    0.
                } else {
                    let p = now.duration_since(arrived).as_secs_f32() / DROP_SECONDS;
                    if p < 1. { -40. * (1. - geom::ease_in_out(p)) } else { 0. }
                };
                let accent = if m == 0 { d.accent } else { theme::partner_accent(d.accent) };
                let name = format!("{}_{}_{}", seat.avatar, seat.outfit, theme::state_mood(seat.state));
                if let Some(l) = self.image(ImageKey::Sheet { name, accent, lying: false }, cx) {
                    let frame = if reduced { 0 } else { (t * l.fps) as usize % l.frames.max(1) };
                    let me = Item::Image { img: l.image.clone(), frame, x: sx, y: sy + drop, w: 200. * s, h: 250. * s };
                    occluders.entry(i).or_default().push(me.clone());
                    items.push(me);
                }
                let kind = if two { HitKind::Agent(d.index, m) } else { HitKind::Desk(d.index) };
                hits.push(Hit { kind, shape: Shape::Rect(bx, by, size, size * 1.08) });
                if two {
                    let on = selected == Some(d.index) && active == m;
                        let cy = by + size * 1.08 + 5. - 12.5;
                    overlays.push(Item::Badge { cx: bx + size / 2., cy, text: (m + 1).to_string(), on });
                    // The rest, after agent 2's number; a click opens agent 3.
                    if m == 1 && !d.more.is_empty() {
                        let on = selected == Some(d.index) && active >= 2;
                        let cx_ = bx + size / 2. + 28.;
                        overlays.push(Item::Badge { cx: cx_, cy, text: format!("+{}", d.more.len()), on });
                        hits.push(Hit { kind: HitKind::Agent(d.index, 2), shape: Shape::Circle(cx_, cy, 14.) });
                    }
                }
                if let Some((text, bg)) = theme::state_bubble(seat.state) {
                    let bob = if reduced { 0. } else { -7. * (0.5 - 0.5 * (t / 1.4 * std::f32::consts::TAU).cos()) };
                    let cx_ = bx + size * if two { [0.3, 0.78][m] } else { 0.5 };
                    overlays.push(Item::Bubble { cx: cx_, top: by - 30. + bob, text, bg });
                }
            }
            // Working: code symbols float up, one a second.
            if !reduced && !two && d.seats.first().is_some_and(|s| s.state == State::Working) {
                for (k, (text, dx, dy)) in [("{ }", 34., -118.), (">_", 58., -108.), ("+1", 80., -98.)].into_iter().enumerate() {
                    let p = ((t - k as f32) / 3.0).rem_euclid(1.0);
                    let alpha = if p < 0.15 { p / 0.15 } else { 1. - (p - 0.15) / 0.85 };
                    let rise = 52. * (1. - (1. - p).powi(2));
                    items.push(Item::Float { text, x: foot.0 + dx, y: foot.1 + dy - rise, alpha });
                }
            }
            // The label under the desk's agents, and + on an empty desk.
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
            let (lx, ly) = if two { (foot.0 + 5., foot.1 + 46.) } else { (foot.0, foot.1 + 1.) };
            // Roughly the painted label: 13-unit text, 8-unit dots (paint.rs).
            let (name, sub) = life::tag(d, pose);
            let chars = name.chars().count().min(22) + sub.map_or(0, |s| s.len() + 1);
            let est = 36. + 7.3 * chars as f32;
            hits.push(Hit { kind: HitKind::Desk(d.index), shape: Shape::Rect(lx - est / 2., ly, est, 25.) });
            overlays.insert(0, Item::Label { cx: lx, top: ly, text: name, sub, bg, fg, dots, struck: d.missing, lamp: d.lamp });
            // A missing folder's only action is Remove desk (SPEC §13).
            if !on && !d.missing {
                overlays.push(Item::Plus { cx: foot.0, cy: foot.1 - 50. });
                hits.push(Hit { kind: HitKind::Quick(d.index), shape: Shape::Circle(foot.0, foot.1 - 50., 26.) });
            }
        }
        self.away_3d(&desks, &order, &ground, &occluders, t, &mut items, &mut hits, cx);
        // Labels first, then + buttons and bubbles on top of everything.
        overlays.sort_by_key(|i| !matches!(i, Item::Label { .. }));
        items.extend(overlays);
        self.arrived.retain(|id, _| desks.iter().any(|d| d.seats.iter().any(|s| s.id == *id)));
        Scene { items, hits, room, zoom_cell, reduced, pixel: None }
    }

    /// Pixel: the wheel scrolls the room; it stops at both ends.
    fn scroll_wheel(&mut self, ev: &gpui::ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let dy = f32::from(ev.delta.pixel_delta(px(40.)).y);
        let s = self.scroll.get();
        self.scroll.set((s - dy).max(0.));
        cx.notify();
    }
}

/// How high a pendant lamp's shade hangs, in room units (the wall is 2.2).
const PENDANT_Z: f32 = 3.5;

/// The floor point under a desk's pendant lamp: over the desk, behind the
/// agents, and high enough to clear their heads and bubbles.
fn lamp_spot(o: (f32, f32)) -> (f32, f32) {
    (o.0 + 1.7, o.1 + 1.0)
}

/// A circle on the floor around room point `c`, as screen points.
fn floor_ellipse(c: (f32, f32), r: f32) -> Vec<(f32, f32)> {
    (0..24)
        .map(|i| {
            let a = i as f32 / 24. * std::f32::consts::TAU;
            at(c.0 + r * a.cos(), c.1 + r * a.sin(), 0.)
        })
        .collect()
}

const TILES: [Tile; 6] = [
    Tile("window", (290., 10.), (120., 220.)),
    Tile("wave_screen", (-160., 10.), (160., 160.)),
    Tile("sticky_notes", (-330., -60.), (130., 130.)),
    Tile("picture", (-480., -160.), (130., 130.)),
    Tile("coffee_corner", (150., 90.), (310., 290.)),
    Tile("plant", (30., 70.), (60., 90.)),
];

impl Render for OfficeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let t = now.duration_since(self.start).as_secs_f32();
        self.scale_factor = window.scale_factor();
        let Scene { items, hits, room, zoom_cell, reduced, pixel } = self.scene(t, now, cx);
        self.slow.set(pixel.is_some());
        // Pixel: bring a newly selected desk into view.
        let selected = self.hq.read(cx).selected;
        if let Some(l) = pixel
            && selected != self.scrolled_to
        {
            self.scrolled_to = selected;
            let start = {
                let hq = self.hq.read(cx);
                hq.floor_desks(hq.floor.min(hq.floor_count() - 1))
            };
            if let Some(d) = selected.filter(|d| start.contains(d)) {
                let (_, top) = pixel::cell_origin(d - start.start, l.cols);
                let (_, h) = self.view.get();
                let (y0, y1) = ((top - pixel::ROWS_TOP) * l.s, (top + pixel::CELL_H + 4.) * l.s);
                let s = self.scroll.get();
                if y0 < s {
                    self.scroll.set(y0);
                } else if y1 > s + h {
                    self.scroll.set(y1 - h);
                }
            }
        }
        *self.hits.borrow_mut() = hits;
        if self.cam_from.is_some_and(|(s, _)| now.duration_since(s).as_secs_f32() >= CAM_SECONDS) {
            self.cam_from = None;
        }
        // Smooth camera moves and arrivals get every frame, not 15 fps.
        if self.cam_from.is_some() || (!reduced && self.arrived.values().any(|a| now.duration_since(*a).as_secs_f32() < DROP_SECONDS)) {
            window.request_animation_frame();
        }
        let cam_cell = self.cam.clone();
        let cam_from = self.cam_from;
        let zoomed = self.zoomed;
        let hovered = self.hovered.is_some();
        let any_desk = !self.hq.read(cx).office.desks.is_empty() && pixel.is_none();
        // No floors on the very first screen (SPEC §3): nothing to group yet.
        let has_desks = !self.hq.read(cx).office.desks.is_empty();
        // 3D: over the room's empty corner. Pixel art fills the width, so the
        // building stands above the room instead, where the tabs were.
        let floors = (pixel.is_none() && has_desks).then(|| self.building(false, cx));
        let tower = (pixel.is_some() && has_desks).then(|| self.building(true, cx));
        let empty = self.empty_floor(cx);
        let (view, scroll) = (self.view.clone(), self.scroll.clone());

        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .flex()
            .flex_col()
            .children(tower.map(|b| div().flex_none().relative().px(px(20.)).pt(px(4.)).pb(px(6.)).flex().child(b)))
            .child(div()
            .flex_1()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .cursor(if hovered { CursorStyle::PointingHand } else { CursorStyle::Arrow })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_scroll(cx.listener(Self::scroll_wheel))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| {
                        let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                        if view.get() != (w, h) {
                            view.set((w, h));
                            window.refresh();
                        }
                        paint::sky(bounds, t, reduced, window);
                        if let Some(l) = pixel {
                            // Centred across, centred down when it fits, else scrolled;
                            // the corner lands on a whole device pixel.
                            let sf = window.scale_factor();
                            let (rw, rh) = (l.width() * l.s, l.height() * l.s);
                            let max = (rh - h).max(0.);
                            let s = scroll.get().min(max);
                            scroll.set(s);
                            let top = if rh <= h { ((h - rh) / 2.).floor() } else { -s };
                            let snap = |v: f32| (v * sf).round() / sf;
                            let origin = bounds.origin + gpui::point(px(snap((w - rw) / 2.)), px(snap(top)));
                            let origin = gpui::point(px(snap(f32::from(origin.x))), px(snap(f32::from(origin.y))));
                            let cam = Cam { k: l.s, fx: 0., fy: 0., origin, w: 0., h: 0. };
                            cam_cell.set(cam);
                            paint::paint(&items, &cam, bounds, window, cx);
                            return;
                        }
                        let k = room.fit(w, h) * if zoom_cell.is_some() { geom::ZOOM } else { 1.0 };
                        let (fx, fy) = room.focus(zoom_cell);
                        let mut cam = Cam { k, fx, fy, origin: bounds.origin, w, h };
                        if let Some((start, from)) = cam_from {
                            let e = geom::ease_in_out(now.duration_since(start).as_secs_f32() / CAM_SECONDS);
                            let lerp = |a: f32, b: f32| a + (b - a) * e;
                            cam.k = lerp(from.k, cam.k);
                            cam.fx = lerp(from.fx, cam.fx);
                            cam.fy = lerp(from.fy, cam.fy);
                        }
                        cam_cell.set(cam);
                        paint::paint(&items, &cam, bounds, window, cx);
                    },
                )
                .size_full(),
            )
            .children(floors)
            .children(empty)
            .when(any_desk, |d| d.child(
                div()
                    .absolute()
                    .top(px(8.))
                    .right(px(16.))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(round_button("zoom-desk", paint::Icon::ZoomIn, zoomed, cx.listener(|this, _, _, cx| this.set_zoom(true, cx))))
                    .child(round_button("zoom-all", paint::Icon::Fit, !zoomed, cx.listener(|this, _, _, cx| this.set_zoom(false, cx)))),
            )))
    }
}

fn round_button(
    id: &'static str,
    icon: paint::Icon,
    _active: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .size(px(32.))
        .rounded(px(8.))
        .bg(rgb(theme::pal().card))
        .shadow_sm()
        .cursor_pointer()
        .hover(|s| s.bg(rgb(theme::pal().card_hover)))
        .on_click(on_click)
        .child(canvas(|_, _, _| {}, move |b, _, window, _| paint::icon(icon, b, window)).size_full())
}
