//! The window: office on the left, the selected agent's terminal on the
//! right (or below, under 900 px), with a divider between (SPEC §1).

mod accounts;
mod answer;
mod dialogs;
mod floors;
mod list;
mod rail;
mod settings;
mod terminals;
pub mod work;

use dialogs::Who;

use crate::hq::{Connection, DeskView, Hq, HqEvent};
use crate::office::{OfficeEvent, OfficeView};
use crate::term::{TermEvent, TermView};
use crate::theme::{self, FONT_MONO, FONT_TERM_UI, FONT_TITLE, FONT_UI};
use codes_hq_model::{Fold, Outfit, State};
use gpui::{PathPromptOptions, 
    AnyElement, Context, CursorStyle, Entity, FontWeight, MouseButton, MouseMoveEvent, SharedString,
    StyleRefinement, Subscription, Window, canvas, div, prelude::*, px, relative, rgb,
};

/// An agent's or terminal's id and the herdr-core terminal behind it.
type Pane = (String, codes_hq_backend::TerminalId);

/// Under this width the terminal goes below the office (SPEC §1).
const STACK_BELOW: f32 = 900.;

/// Under `STACK_BELOW` the terminal sits below the office, not beside it.
fn stacked(window: &Window) -> bool {
    f32::from(window.viewport_size().width) < STACK_BELOW
}
/// The terminal's share of the window (SPEC §1).
const SPLIT_MIN: f32 = 0.26;
const SPLIT_MAX: f32 = 0.64;

/// macOS has no title bar here: its close, minimise and zoom buttons sit
/// over the office header, top left, at this spot.
pub const TRAFFIC_LIGHTS: gpui::Point<gpui::Pixels> = gpui::point(px(18.), px(32.));
const MAC: bool = cfg!(target_os = "macos");
/// The room a header leaves on its left for those buttons (none elsewhere).
const LIGHTS_ROOM: f32 = if MAC { 88. } else { 20. };
/// The room the folded rail leaves above its buttons for them.
const LIGHTS_BELOW: f32 = if MAC { 60. } else { 10. };
/// The buttons' middle, from the top: the folded strip centres on it.
const LIGHTS_MIDDLE: f32 = 39.;

pub struct Root {
    hq: Entity<Hq>,
    /// The attached panes (one, or two with See both or Split): agent or
    /// terminal id, the herdr-core terminal, the view.
    terms: Vec<(String, codes_hq_backend::TerminalId, Entity<TermView>, Subscription)>,
    /// Commands attached in the background (D19), not on screen.
    kept: Vec<(String, codes_hq_backend::TerminalId, Entity<TermView>, Subscription)>,
    term_font: SharedString,
    term_size: f32,
    office: Entity<OfficeView>,
    /// Changes and Files (E1, E2).
    work: Entity<work::WorkView>,
    /// The Add projects dialog, while open.
    /// The folder picker for Add project is open (D35).
    picking: bool,
    /// The divider is being dragged.
    dragging: bool,
    /// The left button went down on the top bar: the next mouse move hands
    /// the window to Hyprland to move (see `grab_area`).
    window_grab: bool,
    /// Settings is open (SPEC §11).
    settings_open: bool,
    /// Change avatar is open for this desk and seat (SPEC §12).
    dress: Option<(usize, usize)>,
    /// Manage floors is open (D31), what it asks, and the field being typed in.
    floors_open: bool,
    /// The "Work ▾" menu in the desk header is open.
    floor_menu: bool,
    /// The agent whose long question shows whole under its waiting line (E3).
    ask_open: Option<String>,
    /// The agent whose question card is open beside the rail (E3).
    ask_pop: Option<String>,
    floor_ask: floors::FloorAsk,
    floor_field: Option<floors::FloorField>,
    floor_text: String,
    floor_focus: gpui::FocusHandle,
    /// Settings › Agents: the Add an agent form while it's open (E6).
    agent_form: Option<accounts::AgentForm>,
    agent_focus: gpui::FocusHandle,
    /// The display's scale factor, for sharp pixel characters.
    scale_factor: f32,
    /// A notification was clicked: the agent to open.
    clicked: futures::channel::mpsc::UnboundedSender<String>,
    _observe: Subscription,
    _office_events: Subscription,
    _alerts: Subscription,
    _visibility: Subscription,
    /// The first frame has been timed (`CODES_HQ_TIMING=1`).
    timed: bool,
    _clicks: gpui::Task<()>,
}

impl Root {
    pub fn new(hq: Entity<Hq>, term_font: SharedString, term_size: f32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&hq, |_, _, cx| cx.notify());
        let office = cx.new(|cx| OfficeView::new(hq.clone(), cx));
        let office_events = cx.subscribe_in(&office, window, |this, _, ev: &OfficeEvent, window, cx| this.office_event(ev, window, cx));
        let alerts = cx.subscribe_in(&hq, window, |this, _, ev: &HqEvent, window, cx| match ev {
            HqEvent::Alert(agent) => this.alert(agent, window, cx),
        });
        // No animation work while the window can't be seen (ARCHITECTURE.md),
        // the office is folded into the rail (D21) or a page covers it (D33):
        // `sync_office_visible` weighs all three.
        let visibility = cx.observe_window_visibility(window, |this: &mut Self, v, _, cx| {
            // git status is only polled while the window can be seen.
            let visible = v.is_visible();
            this.hq.update(cx, |hq, _| hq.window_shown = visible);
            this.sync_office_visible(cx);
        });
        if hq.read(cx).office.settings.office_fold != Fold::Open {
            office.update(cx, |o, cx| o.set_visible(false, cx));
        }
        let (clicked, mut clicks) = futures::channel::mpsc::unbounded::<String>();
        let click_task = cx.spawn_in(window, async move |this, cx| {
            use futures::StreamExt;
            while let Some(agent) = clicks.next().await {
                let alive = this.update_in(cx, |this, window, cx| {
                    this.open_agent(&agent, window, cx);
                    window.activate_window();
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        let work = cx.new(|cx| work::WorkView::new(hq.clone(), cx));
        Self {
            hq,
            terms: Vec::new(),
            kept: Vec::new(),
            term_font,
            term_size,
            work,
            office,
            picking: false,
            dragging: false,
            window_grab: false,
            settings_open: false,
            dress: None,
            floors_open: false,
            floor_menu: false,
            ask_open: None,
            ask_pop: None,
            floor_ask: Default::default(),
            floor_field: None,
            floor_text: String::new(),
            floor_focus: cx.focus_handle(),
            agent_form: None,
            agent_focus: cx.focus_handle(),
            scale_factor: window.scale_factor(),
            clicked,
            _observe: observe,
            _office_events: office_events,
            _alerts: alerts,
            _visibility: visibility,
            timed: false,
            _clicks: click_task,
        }
    }

    /// An agent needs you or is done, or a command stopped. A notification
    /// only when you're looking somewhere else (SPEC §13). A sound (D26) for
    /// needs you and a stopped command unless that pane is on screen in the
    /// focused window; for done, only when the window isn't focused.
    fn alert(&mut self, agent: &str, window: &mut Window, cx: &mut Context<Self>) {
        use crate::sound::Sound;
        let hq = self.hq.read(cx);
        if hq.demo {
            return;
        }
        let Some(w) = hq.waiting(usize::MAX).into_iter().find(|w| w.agent == agent) else { return };
        let active = window.is_window_active();
        let looking = active && hq.shown().iter().any(|id| id == agent);
        let sound = match w.state {
            _ if w.terminal => Some(Sound::Stopped),
            State::NeedsYou => Some(Sound::NeedsYou),
            State::Done => Some(Sound::Done),
            _ => None,
        };
        let urgent = sound > Some(Sound::Done);
        if let Some(s) = sound.filter(|_| hq.office.settings.sounds && if urgent { !looking } else { !active }) {
            crate::sound::play(s);
        }
        if !active {
            crate::notify::send(w.title, w.line.unwrap_or_default(), w.agent, self.clicked.clone());
        }
    }

    /// Selects the agent's desk (and floor) and puts the keyboard in its terminal.
    fn open_agent(&mut self, agent: &str, window: &mut Window, cx: &mut Context<Self>) {
        let office = &self.hq.read(cx).office;
        if let Some((desk, m)) = office.find_agent(agent) {
            self.office_event(&OfficeEvent::PickAgent(desk, m), window, cx);
        } else if let Some((desk, t)) = office.find_terminal(agent) {
            self.hq.update(cx, |hq, cx| hq.select_term(desk, t, cx));
            self.focus_terminal(window, cx);
        }
    }

    /// Attaches the panes on screen and lets go of the rest. Commands at a
    /// desk (D19) stay attached in the background while they run: herdr-core
    /// can't show a finished one, so this keeps how it ended readable.
    fn sync_term(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::hq::Run;
        let hq = self.hq.read(cx);
        let want: Vec<Pane> = hq.shown().into_iter().filter_map(|id| Some((id.clone(), hq.terminal_of(&id)?))).collect();
        let has = |id: &str, t: &codes_hq_backend::TerminalId| self.terms.iter().chain(&self.kept).any(|p| p.0 == id && p.1 == *t);
        let keep: Vec<Pane> = hq
            .office
            .desks
            .iter()
            .flat_map(|d| d.terminals.iter())
            .filter(|t| t.command.is_some())
            .filter_map(|t| Some((t.id.clone(), hq.terminal_of(&t.id)?)))
            .filter(|p| !want.contains(p))
            // A running one gets attached; an ended one only stays if it was.
            .filter(|(id, t)| hq.run_of(id) == Some(Run::Running) || has(id, t))
            .collect();
        let active = hq.current();
        let backend = hq.backend();
        let same = |a: &[Pane], b: &[(String, codes_hq_backend::TerminalId, Entity<TermView>, Subscription)]| {
            a.len() == b.len() && a.iter().zip(b).all(|(w, t)| w.0 == t.0 && w.1 == t.1)
        };
        // Same panes on the same terminals (Run again swaps the terminal).
        if same(&want, &self.terms) && same(&keep, &self.kept) {
            return;
        }
        let mut pool = std::mem::take(&mut self.terms);
        pool.append(&mut self.kept);
        for (list, shown) in [(want, true), (keep, false)] {
            for (id, terminal) in list {
                let item = match pool.iter().position(|t| t.0 == id && t.1 == terminal) {
                    Some(i) => pool.remove(i),
                    None => {
                        let Some(backend) = backend.clone() else { continue };
                        let (font, size) = (self.term_font.clone(), self.term_size);
                        let view = cx.new(|cx| TermView::new(backend, terminal.clone(), font, size, cx));
                        let hq = self.hq.clone();
                        let agent = id.clone();
                        let sub = cx.subscribe(&view, move |_, _, ev: &TermEvent, cx| match ev {
                            TermEvent::Typed => hq.update(cx, |hq, cx| hq.typed(&agent, cx)),
                            TermEvent::Focused => hq.update(cx, |hq, cx| hq.focus_pane(&agent, cx)),
                        });
                        (id, terminal, view, sub)
                    }
                };
                if shown && active.as_deref() == Some(item.0.as_str()) && !self.terms.iter().any(|t| t.0 == item.0) {
                    let focus = item.2.read(cx).focus_handle().clone();
                    window.focus(&focus, cx);
                }
                if shown { self.terms.push(item) } else { self.kept.push(item) }
            }
        }
    }

    /// The app's shortcuts (M8), all on Ctrl+Shift so they never reach
    /// Claude Code or Hyprland. They're caught before the terminal sees them.
    /// Esc closes Settings or Change avatar.
    fn shortcut(&mut self, ev: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &ev.keystroke.modifiers;
        if ev.keystroke.key == "escape" && !m.modified() && self.floors_open {
            // The Floors window's own keys handle Esc while it has them.
            self.close_floors(window, cx);
            cx.stop_propagation();
            return;
        }
        if ev.keystroke.key == "escape" && !m.modified() && (self.settings_open || self.dress.is_some()) {
            // Change avatar sits on top, so Esc closes it first.
            if self.dress.take().is_none() {
                self.set_settings(false, cx);
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if !(m.control && m.shift) || m.alt || m.platform {
            return;
        }
        let (selected, n, seats) = {
            let hq = self.hq.read(cx);
            let seats = hq.selected.and_then(|d| hq.office.desks.get(d)).map_or(0, |d| d.agents.len());
            (hq.selected, hq.office.desks.len(), seats)
        };
        match ev.keystroke.key.to_lowercase().as_str() {
            "n" => {
                let Some(id) = self.hq.read(cx).next_in(State::NeedsYou) else { return cx.stop_propagation() };
                self.open_agent(&id, window, cx);
            }
            k @ ("up" | "down") if n > 0 => {
                let d = match (selected, k) {
                    (None, _) => 0,
                    (Some(d), "up") => (d + n - 1) % n,
                    (Some(d), _) => (d + 1) % n,
                };
                self.office_event(&OfficeEvent::Pick(d), window, cx);
            }
            // 1 to 9, or what Shift makes of them on a US layout.
            k if selected.is_some() && agent_key(k).is_some() => {
                let seat = agent_key(k).unwrap_or_default();
                if seat < seats {
                    self.office_event(&OfficeEvent::PickAgent(selected.unwrap(), seat), window, cx);
                }
            }
            "b" if seats > 1 => {
                self.hq.update(cx, |hq, cx| hq.toggle_see_both(cx));
                self.focus_terminal(window, cx);
            }
            "a" => self.open_add(window, cx),
            "o" => self.toggle_office(window, cx),
            "," | "<" => self.set_settings(!self.settings_open, cx),
            // Copy and paste belong to the terminal (Ctrl+Shift+C/V).
            _ => return,
        }
        cx.stop_propagation();
    }

    /// A click in the office. Selecting puts the keyboard in the terminal (SPEC §7).
    fn office_event(&mut self, ev: &OfficeEvent, window: &mut Window, cx: &mut Context<Self>) {
        match *ev {
            OfficeEvent::Add => return self.open_add(window, cx),
            OfficeEvent::Floors => return self.open_floors(window, cx),
            OfficeEvent::Pick(desk) => self.hq.update(cx, |hq, cx| hq.select(desk, cx)),
            OfficeEvent::PickAgent(desk, m) => self.hq.update(cx, |hq, cx| hq.select_agent(desk, m, cx)),
            OfficeEvent::OpenTerm(desk, t) => self.hq.update(cx, |hq, cx| hq.select_term(desk, t, cx)),
            OfficeEvent::Quick(desk) => self.hq.update(cx, |hq, cx| {
                hq.select(desk, cx);
                // + starts the last account straight away, else the chooser shows (SPEC §5).
                if let Some(account) = hq.office.desks.get(desk).and_then(|d| d.last_account.clone())
                    && !hq.is_missing(desk)
                {
                    hq.start(desk, account, cx);
                }
            }),
        }
        self.focus_terminal(window, cx);
    }

    /// Add project (D35): the desktop's folder picker (xdg portal); each
    /// folder picked gets a desk on the open floor.
    fn open_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: true, prompt: Some("Add desk".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let answer = rx.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.picking = false;
                match answer {
                    Ok(Ok(Some(folders))) if !folders.is_empty() => this.hq.update(cx, |hq, cx| {
                        let floor = hq.floor_for_new_desks();
                        hq.add_desks(folders, floor, cx);
                    }),
                    Ok(Err(e)) => this.hq.update(cx, |hq, cx| {
                        hq.notice = Some(format!("The folder picker didn't open: {e}"));
                        cx.notify();
                    }),
                    _ => {}
                }
                this.focus_terminal(window, cx);
            });
        })
        .detach();
    }

    /// Puts the keyboard in the open agent's terminal.
    fn focus_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_term(window, cx);
        let active = self.hq.read(cx).current();
        if let Some((_, _, view, _)) = self.terms.iter().find(|t| Some(&t.0) == active.as_ref()) {
            let focus = view.read(cx).focus_handle().clone();
            window.focus(&focus, cx);
        }
    }

    /// The office header: title, count and the state counters (SPEC §2).
    fn office_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let hq = self.hq.read(cx);
        let n = hq.office.desks.len();
        let subtitle = match n {
            0 => "No projects yet".to_string(),
            1 => "1 project".to_string(),
            n => format!("{n} projects"),
        };
        // Every live agent's state, in desk order, for the counters.
        let mut agents: Vec<(usize, State)> = Vec::new();
        for (i, d) in hq.office.desks.iter().enumerate() {
            for a in &d.agents {
                let st = hq.agent_state(&a.id);
                if st != State::NoSession {
                    agents.push((i, st));
                }
            }
            // Claude started by hand in a terminal counts too (D36).
            agents.extend(d.terminals.iter().filter_map(|t| hq.claude_in(&t.id)).map(|st| (i, st)));
        }
        let mut chips = div().flex().flex_wrap().items_center().gap(px(6.));
        let pal = theme::pal();
        for (state, one, many, bg, fg) in [
            (State::NeedsYou, "needs you", "need you", 0xFFE0C2, theme::INK),
            (State::Done, "done", "done", 0xE2F6C0, theme::INK),
            (State::Working, "working", "working", pal.card, pal.text),
            (State::Idle, "idle", "idle", pal.card, pal.text),
        ] {
            let desks: Vec<usize> = agents.iter().filter(|(_, s)| *s == state).map(|(d, _)| *d).collect();
            if desks.is_empty() {
                continue;
            }
            let label = format!("{} {}", desks.len(), if desks.len() == 1 { one } else { many });
            // Clicking jumps to the next agent in that state.
            let (next, first) = (hq.next_in(state), desks[0]);
            chips = chips.child(
                div()
                    .id(SharedString::from(format!("chip-{one}")))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .h(px(30.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .bg(rgb(bg))
                    .font_family(FONT_UI)
                    .text_size(px(13.))
                    .text_color(rgb(fg))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| match &next {
                        Some(id) => this.open_agent(id, window, cx),
                        None => this.office_event(&OfficeEvent::Pick(first), window, cx),
                    }))
                    .child(div().size(px(8.)).rounded_full().bg(rgb(theme::state_dot(state))))
                    .child(label),
            );
        }
        self.grab_area(div(), cx)
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .pt(px(14.))
            .pb_2()
            .pl(px(LIGHTS_ROOM))
            .pr_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        // Fold the office into the list, or the strip in a narrow window (D44).
                        div()
                            .id("collapse-office")
                            .flex_none()
                            .size(px(30.))
                            .rounded(px(8.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(rgb(pal.card))
                            .shadow_sm()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(pal.card_hover)))
                            .on_click(cx.listener(|this, _, window, cx| this.toggle_office(window, cx)))
                            .child(rail::sidebar_icon(pal.text)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .font_family(FONT_TITLE)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(17.))
                                    .text_color(rgb(pal.text))
                                    .child("Codes HQ"),
                            )
                            .child(div().font_family(FONT_UI).text_size(px(13.)).text_color(rgb(pal.muted)).child(subtitle)),
                    ),
            )
            .child(chips.when(n > 0, |c| {
                c.child(
                    div()
                        .id("add-project")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .h(px(30.))
                        .pl(px(9.))
                        .pr(px(11.))
                        .rounded(px(8.))
                        .bg(rgb(pal.button))
                        .font_family(FONT_UI)
                        .text_size(px(13.))
                        .text_color(rgb(pal.button_text))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, window, cx| this.open_add(window, cx)))
                        .child(div().text_size(px(16.)).child("+"))
                        .child("Add project"),
                )
            }).child(
                // Settings (SPEC §11).
                div()
                    .id("settings")
                    .size(px(30.))
                    .rounded(px(8.))
                    .bg(rgb(pal.card))
                    .shadow_sm()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(pal.card_hover)))
                    .on_click(cx.listener(|this, _, _, cx| this.set_settings(true, cx)))
                    .child(canvas(|_, _, _| {}, |b, _, window, _| gear(b, window, theme::pal().text)).size_full()),
            ))
            .into_any_element()
    }

    /// Under the office: who's waiting for you, at most four (SPEC §9, D22).
    /// Written like terminal output: one `>` line each, in the terminal font.
    /// `side` is the folded list's narrow copy (D44): the terminal's colours
    /// rather than the sky's, and each line wraps, the question and its
    /// buttons under the name.
    pub(super) fn waiting_bar(&self, side: bool, cx: &mut Context<Self>) -> AnyElement {
        let pal = theme::pal();
        let (waiting, reduced) = {
            let hq = self.hq.read(cx);
            (hq.waiting(4), hq.config.motion == codes_hq_model::config::Motion::Reduced)
        };
        let prompt = || div().flex_none().w(px(14.)).text_color(rgb(pal.term_muted)).child(">");
        let mut bar = div()
            .id("waiting")
            .flex_none()
            .flex()
            .flex_col()
            .py(px(8.))
            // The sky's lowest band, which the room fades into (D20): no edge.
            .map(|d| if side { d.px(px(4.)).border_t_1().border_color(rgb(pal.term_border)) } else { d.px(px(10.)).bg(rgb(pal.sky[2])) })
            .font_family(FONT_MONO)
            .text_size(px(if side { 12. } else { 13. }))
            .text_color(rgb(pal.term_fg));
        if waiting.is_empty() {
            return bar
                .child(
                    div()
                        .h(px(26.))
                        .px(px(6.))
                        .flex()
                        .items_center()
                        .child(prompt())
                        .child(div().text_color(rgb(pal.term_muted)).child("Nobody is waiting for you"))
                        .child(div().ml(px(2.)).w(px(7.)).h(px(15.)).bg(rgb(pal.term_muted))),
                )
                .into_any_element();
        }
        for w in waiting {
            let (word, color) = match (w.terminal, w.state) {
                (true, _) => ("Stopped", crate::hq::LAMP_STOPPED),
                (_, State::NeedsYou) => ("Needs you", theme::state_dot(State::NeedsYou)),
                (_, s) => ("Done", theme::state_dot(s)),
            };
            // On Evening's peach sky the bright state colours are too faint as text.
            let color = if !side && theme::look() == theme::Look::Evening { theme::blend(color, theme::INK, 0.5) } else { color };
            let agent = w.agent.clone();
            let face = self.ring_face(&w, 22., reduced, cx);
            // A question the office can answer (E3): its own words and buttons.
            let opened = self.ask_open.as_deref() == Some(w.agent.as_str());
            let line = match &w.ask {
                Some(ask) if opened && !ask.is_short() => Some(format!("{} this?", ask.verb)),
                Some(ask) => Some(answer::line_question(ask)),
                None => w.line.clone(),
            };
            let buttons = match &w.ask {
                Some(ask) => self.line_buttons(&w.agent, Some(ask), cx),
                // Any other question opens the desk.
                None if w.state == State::NeedsYou && !w.terminal => {
                    let open = w.agent.clone();
                    Some(div().flex_none().child(
                        div()
                            .id(SharedString::from(format!("open-wait-{}", w.agent)))
                            .h(px(22.))
                            .px(px(9.))
                            .flex()
                            .items_center()
                            .rounded(px(5.))
                            .border_1()
                            .border_color(rgb(pal.term_muted))
                            .text_size(px(12.))
                            .text_color(rgb(pal.term_text))
                            .cursor_pointer()
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.open_agent(&open, window, cx);
                            }))
                            .child("Open"),
                    ))
                }
                None => None,
            };
            let card = w.ask.as_ref().and_then(|ask| self.whole_card(&w.agent, ask, cx));
            let line = line.map(|line| {
                div()
                    .min_w_0()
                    .text_color(rgb(pal.term_muted))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(if side { line } else { format!("· {line}") })
            });
            let row = div()
                .id(SharedString::from(format!("wait-{}", w.agent)))
                .px(px(6.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(move |s| s.bg(gpui::Rgba { a: 0.10, ..rgb(pal.term_text) }))
                .on_click(cx.listener(move |this, _, window, cx| this.open_agent(&agent, window, cx)));
            let name = div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(rgb(pal.term_text)).child(w.who);
            let word = div().flex_none().text_color(rgb(color)).child(word);
            bar = bar.child(if side {
                // Name and state on the first line, the question and its buttons under it.
                let head = div()
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(prompt())
                    .child(face)
                    .child(name.flex_shrink(1.).min_w_0().truncate())
                    .child(word);
                row.pb(px(4.))
                    .flex()
                    .flex_col()
                    .child(head)
                    .when_some(line, |c, line| c.child(div().pl(px(44.)).child(line)))
                    .when_some(buttons, |c, b| c.child(div().pl(px(44.)).pt(px(4.)).flex().child(b)))
            } else {
                row.h(px(28.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(prompt())
                    .child(face)
                    .child(name)
                    .child(word)
                    .children(line)
                    .children(buttons)
            });
            bar = bar.children(card);
        }
        bar.into_any_element()
    }

    /// First launch: "Your office is empty" over the empty room (SPEC §3).
    fn empty_card(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(relative(0.08))
            .flex()
            .justify_center()
            .px_6()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_4()
                    .pt_6()
                    .px_8()
                    .pb(px(28.))
                    .rounded(px(28.))
                    .bg(rgb(theme::pal().card))
                    .shadow_lg()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .font_family(FONT_TITLE)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(17.))
                                    .text_color(rgb(theme::pal().text))
                                    .child("Your office is empty"),
                            )
                            .child(
                                div()
                                    .font_family(FONT_UI)
                                    .text_size(px(13.))
                                    .text_color(rgb(theme::pal().muted))
                                    .child("Add a project to give it a desk."),
                            ),
                    )
                    .child(
                        div()
                            .id("first-add")
                            .h(px(34.))
                            .px(px(16.))
                            .flex()
                            .items_center()
                            .rounded(px(8.))
                            .bg(rgb(theme::pal().button))
                            .font_family(FONT_TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(13.))
                            .text_color(rgb(theme::pal().button_text))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| this.open_add(window, cx)))
                            .child("Add project"),
                    ),
            )
            .into_any_element()
    }

    /// herdr-core missing or not starting: the whole window says so (SPEC §13).
    fn no_backend(&self, error: String, cx: &mut Context<Self>) -> AnyElement {
        div()
            .size_full()
            .bg(rgb(theme::pal().ground))
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .child(
                div()
                    .max_w(px(620.))
                    .p(px(28.))
                    .rounded(px(30.))
                    .bg(rgb(theme::pal().card))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .font_family(FONT_TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(28.))
                            .text_color(rgb(theme::pal().text))
                            .child("herdr-core isn't running"),
                    )
                    .child(
                        div().font_family(FONT_UI).text_size(px(16.)).text_color(rgb(theme::pal().muted)).child(
                            "Codes HQ keeps your agents' terminals in herdr-core, so they live on when this window closes. \
                             It couldn't be started. If it isn't installed, install it with:",
                        ),
                    )
                    .child(
                        div()
                            .p_3()
                            .rounded(px(12.))
                            .bg(rgb(theme::pal().term_bg))
                            .text_color(rgb(theme::pal().term_text))
                            .font_family(FONT_MONO)
                            .text_size(px(14.))
                            .child("curl -fsSL https://releases.herdr.dev/core/install.sh | sh"),
                    )
                    .child(
                        div()
                            .font_family(FONT_MONO)
                            .text_size(px(13.))
                            .text_color(rgb(theme::pal().muted))
                            .child(format!("Error: {error}")),
                    )
                    .child(
                        div().flex().justify_end().child(
                            div()
                                .id("retry")
                                .h(px(48.))
                                .px(px(26.))
                                .flex()
                                .items_center()
                                .rounded(px(16.))
                                .bg(rgb(theme::pal().button))
                                .font_family(FONT_TITLE)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(17.))
                                .text_color(rgb(theme::pal().button_text))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.hq.update(cx, |hq, cx| hq.connect(cx))))
                                .child("Try again"),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn header(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let desk = self.hq.read(cx).selected?;
        let (name, agent, state, accent) = {
            let hq = self.hq.read(cx);
            let d = hq.office.desks.get(desk)?;
            // The open agent: with two, the one whose tab is on (SPEC §8).
            let agent = hq.desk_agent(desk).cloned();
            let second = agent.as_ref().is_some_and(|a| d.agents.iter().position(|x| x.id == a.id) == Some(1));
            let state = agent.as_ref().map_or(hq.desk_state(desk), |a| hq.agent_state(&a.id));
            let accent = if second { theme::partner_accent(hq.accent(desk)) } else { hq.accent(desk) };
            (d.name(), agent, state, accent)
        };
        // Where the open agent works: its worktree if it has one.
        let folder = agent.as_ref().and_then(|a| {
            let hq = self.hq.read(cx);
            let (d, m) = hq.office.find_agent(&a.id)?;
            let desk = &hq.office.desks[d];
            let w = desk.agents[m].worktree.as_deref();
            Some(crate::add::tilde(&w.map_or(desk.path.clone(), |w| crate::agents::worktree_dir(&desk.path, w))))
        });
        let Some(agent) = agent else {
            // Terminals but no agent (D24): the desk's name, and what's there.
            let n = self.hq.read(cx).office.desks.get(desk)?.terminals.len();
            if n == 0 {
                return None;
            }
            let line = format!("No agent · {n} terminal{}", if n == 1 { "" } else { "s" });
            return Some(
                self.grab_area(div(), cx)
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .py_2()
                    .bg(rgb(theme::pal().term_chrome))
                    .font_family(FONT_TERM_UI)
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(17.)).text_color(rgb(theme::pal().term_text)).child(name))
                            .child(div().text_size(px(13.)).text_color(rgb(theme::pal().term_muted)).child(line)),
                    )
                    .child(div().text_size(px(13.)).child(self.floor_picker(desk, cx)))
                    .into_any_element(),
            );
        };
        let seat = self.hq.read(cx).office.find_agent(&agent.id).map_or(0, |(_, m)| m);
        let avatar = self.hq.read(cx).avatar_of(desk, seat).sprite_name();
        let outfit = self.hq.read(cx).config.outfit(&agent.account);
        let face = self.character(Who(avatar, outfit.sprite(), "idle", accent), 48., None, cx);
        let agent_id = agent.id.clone();
        Some(
            self.grab_area(div(), cx)
                .flex()
                .items_center()
                .gap_3()
                .px_4()
                .py_2()
                .bg(rgb(theme::pal().term_chrome))
                // The agent itself, small; it opens Change avatar (SPEC §12).
                .child(
                    div()
                        .id("change-avatar")
                        .flex_none()
                        .relative()
                        .w(px(52.))
                        .h(px(54.))
                        .flex()
                        .items_end()
                        .justify_center()
                        .rounded(px(10.))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(theme::pal().term_panel)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.dress = Some((desk, seat));
                            cx.notify();
                        }))
                        .child(face)
                        .child(
                            // The pencil badge.
                            div()
                                .absolute()
                                .right(px(-4.))
                                .bottom(px(-4.))
                                .size(px(22.))
                                .rounded_full()
                                .bg(rgb(theme::pal().term_text))
                                .border_2()
                                .border_color(rgb(theme::pal().term_chrome))
                                .child(canvas(|_, _, _| {}, |b, _, window, _| pencil(b, window)).size_full()),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap_2()
                                .font_family(FONT_TERM_UI)
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(px(17.))
                                        .text_color(rgb(theme::pal().term_text))
                                        .child(name),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .font_family(FONT_TERM_UI)
                                .text_size(px(13.))
                                .text_color(rgb(theme::pal().term_muted))
                                .child(div().size(px(8.)).rounded_full().bg(rgb(theme::state_dot(state))))
                                .child(theme::state_title(state))
                                .when_some(folder, |r, f| r.child(div().w(px(6.))).child(div().truncate().child(f))),
                        ),
                )
                // Its floor, and the menu to move the desk (E11Move).
                .child(div().font_family(FONT_TERM_UI).text_size(px(13.)).child(self.floor_picker(desk, cx)))
                .child(
                    div()
                        .px_2()
                        .py(px(2.))
                        .rounded(px(6.))
                        .bg(rgb(theme::account_color(outfit)))
                        .text_color(rgb(theme::ON_BRIGHT))
                        .font_family(FONT_MONO)
                        .text_size(px(12.))
                        .child(agent.account.clone()),
                )
                .child(
                    div()
                        .id("end-session")
                        .px_3()
                        .py(px(5.))
                        .rounded(px(7.))
                        .border_1()
                        .border_color(rgb(theme::pal().term_border))
                        .text_color(rgb(theme::pal().term_text))
                        .font_family(FONT_TERM_UI)
                        .text_size(px(13.))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(theme::pal().term_panel)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let id = agent_id.clone();
                            this.hq.update(cx, |hq, cx| hq.end_session(id, cx));
                        }))
                        .child("End session"),
                )
                .into_any_element(),
        )
    }

    /// "Who should sit here?" for a desk with nobody at it (SPEC §5), or
    /// only Remove desk when its folder is gone (SPEC §13).
    fn chooser(&self, desk: usize, cx: &mut Context<Self>) -> AnyElement {
        let (joining, own_copy, is_git, room_for_term) = {
            let hq = self.hq.read(cx);
            let d = &hq.office.desks[desk];
            let room = d.terminals.len() < codes_hq_model::office::MAX_TERMINALS_PER_DESK;
            (hq.adding_agent && !d.agents.is_empty(), hq.own_copy, hq.git.get(&d.path).copied(), room)
        };
        let (starting, missing, last, path, accent, mut accounts) = {
            let hq = self.hq.read(cx);
            let d = &hq.office.desks[desk];
            // Accounts turned off in Settings › Agents aren't offered (E6).
            // Another program says so on its card: "OpenCode · Work".
            let accounts: Vec<_> = hq
                .config
                .enabled_accounts()
                .map(|(k, a)| {
                    let label = if a.program.is_claude() || a.label == a.program.label() { a.label.clone() } else { format!("{} \u{b7} {}", a.program.label(), a.label) };
                    // OpenCode's own character on its card (D42), the desk's avatar elsewhere.
                    let avatar = hq.avatar_for(None, d.avatars.first().copied().flatten(), k).sprite_name();
                    (k.clone(), label, hq.config.outfit(k), avatar)
                })
                .collect();
            (
                hq.is_starting(desk),
                hq.is_missing(desk),
                d.last_account.clone(),
                crate::add::tilde(&d.path),
                hq.accent(desk),
                accounts,
            )
        };
        accounts.sort_by_key(|(k, _, _, _)| (k != "claude", k.clone()));
        let name = self.hq.read(cx).office.desks[desk].name();
        // A second agent gets the partner colour and doesn't show "last used".
        let accent = if joining { theme::partner_accent(accent) } else { accent };
        let last = if joining { None } else { last };
        let title: SharedString = if missing {
            "This folder is gone".into()
        } else if starting {
            "Starting…".into()
        } else if joining {
            format!("Who should join {name}?").into()
        } else {
            "Who should sit here?".into()
        };
        let mut cards = div().flex().gap(px(14.));
        for (key, label, outfit, avatar) in accounts {
            let is_last = last.as_deref() == Some(key.as_str());
            let note = if is_last { format!("{} · last used", label.trim_end_matches(" account")) } else { label };
            let face = self.character(Who(avatar, outfit.sprite(), "idle", accent), 110., None, cx);
            let k = key.clone();
            cards = cards.child(
                div()
                    .id(SharedString::from(format!("acct-{key}")))
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .pt(px(22.))
                    .pb(px(18.))
                    .px_3()
                    .rounded(px(22.))
                    .bg(rgb(theme::pal().term_panel))
                    .border_2()
                    .border_color(rgb(if outfit == Outfit::Tie { 0xA98BFF } else { 0x2DC4CA }))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(theme::pal().term_line)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let account = key.clone();
                        this.hq.update(cx, |hq, cx| hq.start(desk, account, cx));
                    }))
                    .child(face)
                    .child(
                        div()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(18.))
                            .text_color(rgb(theme::pal().term_text))
                            .child(k),
                    )
                    .child(div().font_family(FONT_UI).text_size(px(15.)).text_color(rgb(theme::pal().term_muted)).child(note)),
            );
        }
        // D24: a terminal without an agent, for a dev server or a quick shell.
        let terminal = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .pt(px(14.))
            .border_t_1()
            .border_color(rgb(theme::pal().term_line))
            .child(
                div()
                    .font_family(FONT_UI)
                    .text_size(px(15.))
                    .text_color(rgb(theme::pal().term_muted))
                    .child("Only need a terminal? Run your shell or a command here, no agent needed."),
            )
            .child(
                div()
                    .id("empty-desk-terminal")
                    .flex_none()
                    .h(px(44.))
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(rgb(theme::pal().term_border))
                    .font_family(FONT_TITLE)
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(15.))
                    .text_color(rgb(theme::pal().term_text))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(theme::pal().term_panel)))
                    .on_click(cx.listener(|this, _, window, cx| this.open_shell(window, cx)))
                    .child(div().font_family(FONT_MONO).text_size(px(13.)).text_color(rgb(theme::pal().term_muted)).child(">_"))
                    .child("Terminal"),
            );
        let remove = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .pt(px(14.))
            .border_t_1()
            .border_color(rgb(theme::pal().term_line))
            .child(
                div().font_family(FONT_UI).text_size(px(15.)).text_color(rgb(theme::pal().term_muted)).child(if missing {
                    "It was moved or deleted. Remove the desk, or put the folder back."
                } else {
                    "Done with this project? Your files stay where they are."
                }),
            )
            .child(
                div()
                    .id("remove-desk")
                    .flex_none()
                    .h(px(44.))
                    .px_4()
                    .flex()
                    .items_center()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(rgb(theme::pal().term_border))
                    .font_family(FONT_TITLE)
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(15.))
                    .text_color(rgb(theme::pal().term_text))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(theme::pal().term_panel)))
                    .on_click(cx.listener(move |this, _, _, cx| this.hq.update(cx, |hq, cx| hq.remove_desk(desk, cx))))
                    .child("Remove desk"),
            );
        div()
            .id("chooser")
            .size_full()
            .overflow_y_scroll()
            .p_6()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(18.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .font_family(FONT_TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(26.))
                            .text_color(rgb(theme::pal().term_text))
                            .child(title),
                    )
                    .child(div().font_family(FONT_MONO).text_size(px(14.)).text_color(rgb(theme::pal().term_muted)).child(path)),
            )
            .when(joining && !starting, |el| {
                el.child(self.where_to_work(own_copy, is_git, cx)).child(
                    div()
                        .font_family(FONT_TITLE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.))
                        .text_color(rgb(theme::pal().term_text))
                        .child("Pick an account to start"),
                )
            })
            .when(!starting && !missing, |el| el.child(cards))
            .when(!starting && !missing && !joining && room_for_term, |el| el.child(terminal))
            .when(!starting && !joining, |el| el.child(remove))
            .into_any_element()
    }

    /// Add agent: in its own copy (default) or the same folder (SPEC §8).
    fn where_to_work(&self, own_copy: bool, is_git: Option<bool>, cx: &mut Context<Self>) -> AnyElement {
        let copy_ok = is_git == Some(true);
        let copy_on = own_copy && copy_ok;
        let option = |id: &'static str, on: bool, enabled: bool, title: &'static str, body: String| {
            div()
                .id(id)
                .flex()
                .items_start()
                .gap_3()
                .py_3()
                .px(px(14.))
                .rounded(px(16.))
                .border_2()
                .border_color(rgb(if on { 0xA98BFF } else { theme::pal().term_line }))
                .when(enabled, |d| d.cursor_pointer())
                .when(!enabled, |d| d.opacity(0.55))
                .child(
                    div()
                        .flex_none()
                        .mt(px(2.))
                        .size(px(20.))
                        .rounded_full()
                        .border_2()
                        .border_color(rgb(if on { 0xA98BFF } else { theme::pal().term_border }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |d| d.child(div().size(px(10.)).rounded_full().bg(rgb(0xA98BFF)))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().font_family(FONT_UI).font_weight(FontWeight::BOLD).text_size(px(16.)).text_color(rgb(theme::pal().term_text)).child(title))
                        .child(div().font_family(FONT_UI).text_size(px(15.)).text_color(rgb(theme::pal().term_muted)).child(body)),
                )
        };
        let copy_body = match is_git {
            Some(true) => "A git worktree with its own branch. The agents can\u{2019}t overwrite each other, and you merge when ready.".to_string(),
            Some(false) => "Not available: this folder isn\u{2019}t a git repository, so there\u{2019}s no copy to make.".to_string(),
            None => "Checking whether this folder is a git repository…".to_string(),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .font_family(FONT_TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(18.))
                    .text_color(rgb(theme::pal().term_text))
                    .child("Where should it work?"),
            )
            .child(option("own-copy", copy_on, copy_ok, "In its own copy", copy_body).when(copy_ok, |d| {
                d.on_click(cx.listener(|this, _, _, cx| this.hq.update(cx, |hq, cx| {
                    hq.own_copy = true;
                    cx.notify();
                })))
            }))
            .child(
                option(
                    "same-folder",
                    !copy_on,
                    true,
                    "In the same folder",
                    "Both edit the same files. Good for a second agent that only reads or reviews.".into(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.hq.update(cx, |hq, cx| {
                    hq.own_copy = false;
                    cx.notify();
                }))),
            )
            .into_any_element()
    }

    /// One tab per agent, then Add agent or See both (SPEC §7), drawn like
    /// herdr desktop's tabs.
    fn tabs(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let hq = self.hq.read(cx);
        let desk = hq.selected?;
        let d = hq.office.desks.get(desk)?;
        if d.agents.is_empty() && d.terminals.is_empty() {
            return None;
        }
        let chip = terminals::tab_chip;
        // Changes or Files open: no agent or terminal tab is the open one.
        let adding = hq.adding_agent || hq.on_work();
        let mut strip = div()
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .pb(px(8.))
            .px_3()
            .bg(rgb(theme::pal().term_chrome));
        for (m, a) in d.agents.iter().enumerate() {
            let state = hq.agent_state(&a.id);
            let current = !adding && !hq.on_term && hq.active == m;
            let on = !adding && (current || (!hq.on_term && hq.see_both && d.agents.len() > 1) || (hq.split && hq.active == m));
            strip = strip.child(
                chip(("tab", m).into(), on)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.hq.update(cx, |hq, cx| hq.select_agent(desk, m, cx));
                        this.focus_terminal(window, cx);
                    }))
                    .child(
                        div()
                            .size(px(18.))
                            .rounded(px(5.))
                            .bg(rgb(if current { theme::SELECTED } else { theme::pal().term_border }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(if current { theme::ON_BRIGHT } else { theme::pal().term_text }))
                            .child((m + 1).to_string()),
                    )
                    .child(a.account.clone())
                    .child(div().text_color(rgb(theme::pal().term_muted)).child(theme::state_title(state)))
                    .child(div().size(px(8.)).rounded_full().bg(rgb(theme::state_dot(state)))),
            );
        }
        if d.agents.len() < codes_hq_model::office::MAX_AGENTS_PER_DESK {
            strip = strip.child(
                chip("add-agent".into(), hq.adding_agent)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.hq.update(cx, |hq, cx| hq.toggle_adding(cx));
                        this.focus_terminal(window, cx);
                    }))
                    .child(div().text_size(px(16.)).child("+"))
                    .child("Add agent"),
            );
        }
        strip = self.terminal_tabs(strip, desk, cx);
        let hq = self.hq.read(cx);
        let d = &hq.office.desks[desk];
        // The view buttons, on the right: Changes and Files (D28), then
        // See both or Agent + terminal.
        let mut views = div().ml_auto().flex().items_center().gap(px(6.));
        let view = hq.view;
        let work = hq.work_folder();
        let is_git = work.as_ref().and_then(|(f, _)| hq.git.get(f)).copied();
        let changed = work.as_ref().and_then(|(f, _)| hq.snaps.get(f)).map(|s| s.status.count());
        if is_git == Some(true) {
            let on = view == DeskView::Changes;
            views = views.child(
                chip("changes".into(), on)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.hq.update(cx, |hq, cx| hq.show_view(if on { DeskView::Panes } else { DeskView::Changes }, cx));
                        this.focus_terminal(window, cx);
                    }))
                    .child("Changes")
                    .when_some(changed.filter(|n| *n > 0), |c, n| {
                        c.child(
                            div()
                                .px(px(6.))
                                .rounded(px(8.))
                                .bg(rgb(theme::pal().term_border))
                                .text_size(px(11.))
                                .text_color(rgb(theme::pal().term_text))
                                .child(n.to_string()),
                        )
                    }),
            );
        }
        if is_git.is_some() {
            let on = view == DeskView::Files;
            views = views.child(chip("files".into(), on).child("Files").on_click(cx.listener(move |this, _, window, cx| {
                this.hq.update(cx, |hq, cx| hq.show_view(if on { DeskView::Panes } else { DeskView::Files }, cx));
                this.focus_terminal(window, cx);
            })));
        }
        if d.agents.len() > 1 {
            views = views.child(
                chip("see-both".into(), hq.see_both)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.hq.update(cx, |hq, cx| hq.toggle_see_both(cx));
                        this.focus_terminal(window, cx);
                    }))
                    .child(if d.agents.len() > 2 { "See all" } else { "See both" }),
            );
        }
        if !d.agents.is_empty() && !d.terminals.is_empty() {
            views = views.child(
                chip("split".into(), hq.split)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.hq.update(cx, |hq, cx| hq.toggle_split(cx));
                        this.focus_terminal(window, cx);
                    }))
                    .child("Agent + terminal"),
            );
        }
        Some(strip.child(views).into_any_element())
    }

    /// The open terminal, or both (SPEC §8): stacked beside the office, side
    /// by side when the terminal is below it. Each sits in a herdr-style
    /// pane with a small title row; the current one gets the blue edge.
    fn panes(&self, stack: bool, cx: &mut Context<Self>) -> AnyElement {
        let mut row = div()
            .size_full()
            .flex()
            .gap(px(6.))
            .p(px(6.))
            .bg(rgb(theme::pal().term_ground))
            .map(|d| if stack { d.flex_row() } else { d.flex_col() });
        let current = self.hq.read(cx).current();
        for (id, _, view, _) in &self.terms {
            let on = self.terms.len() == 1 || current.as_ref() == Some(id);
            let hq = self.hq.read(cx);
            let title = if self.terms.len() == 1 && hq.office.find_agent(id).is_some() {
                // One agent: the desk header already shows name, path and state.
                None
            } else if let Some((d, m)) = hq.office.find_agent(id) {
                let desk = &hq.office.desks[d];
                let slot = &desk.agents[m];
                let state = hq.agent_state(id);
                let folder = slot.worktree.as_deref().map_or(desk.path.clone(), |w| crate::agents::worktree_dir(&desk.path, w));
                terminals::pane_title(
                    terminals::badge((m + 1).to_string(), theme::account_color(hq.config.outfit(&slot.account))),
                    "Claude Code".into(),
                    crate::add::tilde(&folder),
                )
                .child(
                    div()
                        .ml_auto()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .text_color(rgb(theme::pal().term_muted))
                        .child(theme::state_title(state))
                        .child(div().size(px(8.)).rounded_full().bg(rgb(theme::state_dot(state)))),
                )
                .into_any_element()
                .into()
            } else {
                Some(self.terminal_title(id, cx))
            };
            row = row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .pb(px(4.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(if on { theme::pal().term_focus } else { theme::pal().term_panel }))
                    .bg(rgb(theme::pal().term_bg))
                    .children(title)
                    .child(div().flex_1().min_h_0().child(view.clone())),
            );
        }
        row.into_any_element()
    }

    /// herdr's bottom strip: where the agents run, how many, and the
    /// shortcut to the next one that needs you.
    fn status_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let hq = self.hq.read(cx);
        // The open folder's branch, from the git status read every few seconds.
        let branch = hq.work_folder().and_then(|(f, _)| hq.snaps.get(&f)?.status.branch.clone());
        let desks = &hq.office.desks;
        let n = desks.iter().map(|d| d.agents.len()).sum::<usize>();
        let terms = desks.iter().map(|d| d.terminals.len()).sum::<usize>();
        let dot = || div().size(px(3.)).rounded_full().bg(rgb(theme::pal().term_border));
        div()
            .flex_none()
            .h(px(26.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px_3()
            .bg(rgb(theme::pal().term_chrome))
            .border_t_1()
            .border_color(rgb(theme::pal().term_ground))
            .font_family(FONT_TERM_UI)
            .text_size(px(12.))
            .text_color(rgb(theme::pal().term_muted))
            .child("This computer")
            .when_some(branch, |b, name| {
                b.child(dot()).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .child(canvas(|_, _, _| {}, |b, _, window, _| branch_icon(b, window)).size(px(12.)))
                        .child(name),
                )
            })
            .child(dot())
            .child(format!("{n} agent{}", if n == 1 { "" } else { "s" }))
            .when(terms > 0, |b| b.child(dot()).child(format!("{terms} terminal{}", if terms == 1 { "" } else { "s" })))
            .child(div().ml_auto().child("Ctrl ⇧ N  next that needs you"))
            .into_any_element()
    }

    fn message(title: &str, body: String) -> AnyElement {
        div()
            .size_full()
            .p_6()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().font_family(FONT_TITLE).text_size(px(22.)).text_color(rgb(theme::pal().term_text)).child(title.to_string()))
            .child(div().font_family(FONT_UI).text_size(px(14.)).text_color(rgb(theme::pal().term_muted)).child(body))
            .into_any_element()
    }

    fn panel(&mut self, stack: bool, cx: &mut Context<Self>) -> AnyElement {
        let (selected, conn_msg, notice) = {
            let hq = self.hq.read(cx);
            let conn_msg = match &hq.conn {
                Connection::Connecting => Some(("Connecting…", "Talking to herdr-core.".to_string())),
                // The whole window shows this one (Root::no_backend).
                Connection::Failed(_) | Connection::Ready(_) => None,
            };
            (hq.selected, conn_msg, hq.notice.clone())
        };
        let on_work = self.hq.read(cx).on_work();
        let body = if let Some((title, body)) = conn_msg {
            Self::message(title, body)
        } else if on_work {
            self.work.clone().into_any_element()
        } else if !self.terms.is_empty() {
            self.panes(stack, cx)
        } else if let Some(desk) = selected {
            self.chooser(desk, cx)
        } else {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .px_8()
                .font_family(FONT_UI)
                .text_size(px(16.))
                .text_color(rgb(theme::pal().term_muted))
                .child("Terminals open here once you add a project.")
                .into_any_element()
        };
        let header = self.header(cx);
        let tabs = self.tabs(cx);
        let status = self.status_bar(cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::pal().term_ground))
            .children(header)
            .children(tabs)
            .when_some(notice, |el, n| {
                el.child(
                    div()
                        .px_4()
                        .py_2()
                        .bg(rgb(theme::pal().term_alert))
                        .text_color(rgb(theme::pal().term_text))
                        .font_family(FONT_TERM_UI)
                        .text_size(px(13.))
                        .child(n),
                )
            })
            .child(div().flex_1().min_h_0().child(body))
            .child(status)
            .into_any_element()
    }
}

impl Root {
    /// Makes `el` a place to grab the window, like a title bar. Hyprland
    /// draws no title bars, so the app has to ask it to start a move.
    /// Pressing only arms the grab; the move starts when the pointer moves,
    /// so a plain click on a button inside still clicks.
    fn grab_area(&self, el: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        el.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, ev: &gpui::MouseDownEvent, window, _| {
                // macOS: a double-click zooms, as it would on a title bar.
                if cfg!(target_os = "macos") && ev.click_count == 2 {
                    window.titlebar_double_click();
                    return;
                }
                this.window_grab = true
            }),
        )
        .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, _| {
            if this.window_grab {
                this.window_grab = false;
                if ev.pressed_button == Some(MouseButton::Left) {
                    window.start_window_move();
                }
            }
        }))
        .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.window_grab = false))
        .on_mouse_down_out(cx.listener(|this, _, _, _| this.window_grab = false))
    }

    /// Dragging the divider sets the terminal's share (saved on release).
    fn drag(&mut self, ev: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dragging {
            return;
        }
        if ev.pressed_button != Some(MouseButton::Left) {
            self.end_drag(cx);
            return;
        }
        let size = window.viewport_size();
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let f = if w < STACK_BELOW { (h - f32::from(ev.position.y)) / h } else { (w - f32::from(ev.position.x)) / w };
        let f = (f.clamp(SPLIT_MIN, SPLIT_MAX) * 1000.).round() / 1000.;
        self.hq.update(cx, |hq, cx| {
            if hq.office.settings.divider != f {
                hq.office.settings.divider = f;
                cx.notify();
            }
        });
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.dragging {
            self.dragging = false;
            self.hq.read(cx).save();
            cx.notify();
        }
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Connection::Failed(e) = &self.hq.read(cx).conn {
            let e = e.clone();
            return self.no_backend(e, cx);
        }
        self.sync_term(window, cx);
        self.scale_factor = window.scale_factor();
        if !self.timed {
            self.timed = true;
            if std::env::var_os("CODES_HQ_TIMING").is_some()
                && let Some(t) = crate::STARTED.get()
            {
                eprintln!("codes-hq: first frame after {} ms", t.elapsed().as_millis());
            }
        }
        let header = self.office_header(cx);
        let settings_open = self.settings_open;
        let empty = self.hq.read(cx).office.desks.is_empty();
        let split = self.hq.read(cx).office.settings.divider.clamp(SPLIT_MIN, SPLIT_MAX);
        let stack = stacked(window);
        // Settings shows on the office side, even while the office is folded (D33).
        let fold = if settings_open || self.floors_open { Fold::Open } else { self.hq.read(cx).office.settings.office_fold };
        let mut fill = StyleRefinement::default();
        fill.size.width = Some(relative(1.).into());
        fill.size.height = Some(relative(1.).into());
        // The sky runs behind the header, the room and the waiting rows (D20);
        // the room paints the lowest band, which the waiting rows continue.
        let sky = theme::pal().sky;
        let office = if self.floors_open { self.floors_page(window, cx) } else if settings_open { self.settings_page(window, cx) } else { div()
            .size_full()
            .flex()
            .flex_col()
            .bg(gpui::linear_gradient(180., gpui::linear_color_stop(rgb(sky[0]), 0.), gpui::linear_color_stop(rgb(sky[1]), 1.)))
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(self.office.clone().cached(fill))
                    .when(empty, |d| d.child(self.empty_card(cx))),
            )
            .when(!empty, |d| d.child(self.waiting_bar(false, cx)))
            .into_any_element() };
        let panel = self.panel(stack, cx);
        let grip = div().rounded(px(4.)).bg(rgb(theme::pal().term_border));
        let divider = div()
            .id("divider")
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(theme::pal().term_chrome))
            .map(|d| {
                if stack {
                    d.w_full().h(px(10.)).cursor(CursorStyle::ResizeUpDown).child(grip.w(px(44.)).h(px(4.)))
                } else {
                    d.h_full().w(px(10.)).cursor(CursorStyle::ResizeLeftRight).child(grip.w(px(4.)).h(px(44.)))
                }
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.dragging = true;
                    cx.stop_propagation();
                }),
            );
        div()
            .size_full()
            .relative()
            .flex()
            .map(|d| if stack { d.flex_col() } else { d.flex_row() })
            .when(self.dragging, |d| d.cursor(if stack { CursorStyle::ResizeUpDown } else { CursorStyle::ResizeLeftRight }))
            .capture_key_down(cx.listener(Self::shortcut))
            .on_mouse_move(cx.listener(Self::drag))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_drag(cx)))
            .map(|d| {
                if fold != Fold::Open {
                    // The list, the rail or the strip, and the terminal takes the rest (D21, D44).
                    // A narrow window has no room for the list, so it gets the strip.
                    let side = if fold == Fold::List && !stack { self.office_list(cx) } else { self.office_rail(stack, cx) };
                    d.child(side).child(div().flex_1().min_w_0().min_h_0().child(panel))
                } else {
                    d.child(div().flex_1().min_w_0().min_h_0().child(office)).child(divider).child(
                        div()
                            .flex_none()
                            .min_w_0()
                            .min_h_0()
                            .map(|d| if stack { d.w_full().h(relative(split)) } else { d.h_full().w(relative(split)) })
                            .child(panel),
                    )
                }
            })
            .when_some(self.dress, |d, (desk, seat)| d.child(self.avatar_dialog(desk, seat, cx)))
            .into_any_element()
    }
}

/// The settings gear: a toothed cog outline with a round hole (20 px).
pub(crate) fn gear(b: gpui::Bounds<gpui::Pixels>, window: &mut Window, ink: u32) {
    let c = b.center();
    let ink: gpui::Hsla = rgb(ink).into();
    let mut p = gpui::PathBuilder::stroke(px(1.8));
    let (teeth, r_in, r_out) = (8, 6.0_f32, 8.5_f32);
    let step = std::f32::consts::TAU / teeth as f32;
    // Per tooth: valley, up the flank, along the top, down the flank.
    let marks = [(0.0, r_in), (0.18, r_in), (0.30, r_out), (0.52, r_out), (0.64, r_in), (1.0, r_in)];
    let mut first = true;
    for t in 0..teeth {
        for (f, r) in marks {
            let a = (t as f32 + f) * step;
            let q = gpui::point(c.x + px(r * a.cos()), c.y + px(r * a.sin()));
            if first { p.move_to(q); first = false } else { p.line_to(q) }
        }
    }
    p.close();
    for i in 0..=24 {
        let a = i as f32 / 24. * std::f32::consts::TAU;
        let q = gpui::point(c.x + px(2.8 * a.cos()), c.y + px(2.8 * a.sin()));
        if i == 0 { p.move_to(q) } else { p.line_to(q) }
    }
    if let Ok(path) = p.build() {
        window.paint_path(path, ink);
    }
}

/// The small pencil on the header face.
fn pencil(b: gpui::Bounds<gpui::Pixels>, window: &mut Window) {
    let c = b.center();
    let mut p = gpui::PathBuilder::stroke(px(1.8));
    p.move_to(gpui::point(c.x - px(4.), c.y + px(4.)));
    p.line_to(gpui::point(c.x + px(3.), c.y - px(3.)));
    p.move_to(gpui::point(c.x - px(4.), c.y + px(4.)));
    p.line_to(gpui::point(c.x - px(4.5), c.y + px(4.5)));
    if let Ok(path) = p.build() {
        window.paint_path(path, rgb(theme::pal().term_chrome));
    }
}

/// The branch mark in the status bar: a main line and a branch that
/// curves off it, each ending in a ring (12 px).
fn branch_icon(b: gpui::Bounds<gpui::Pixels>, window: &mut Window) {
    let o = b.origin;
    let at = |x: f32, y: f32| gpui::point(o.x + px(x), o.y + px(y));
    let mut p = gpui::PathBuilder::stroke(px(1.2));
    let ring = |p: &mut gpui::PathBuilder, cx: f32, cy: f32| {
        for i in 0..=16 {
            let a = i as f32 / 16. * std::f32::consts::TAU;
            let q = at(cx + 1.6 * a.cos(), cy + 1.6 * a.sin());
            if i == 0 { p.move_to(q) } else { p.line_to(q) }
        }
    };
    ring(&mut p, 3.5, 2.2);
    ring(&mut p, 3.5, 9.8);
    ring(&mut p, 9., 3.5);
    p.move_to(at(3.5, 3.8));
    p.line_to(at(3.5, 8.2));
    p.move_to(at(9., 5.1));
    p.curve_to(at(3.5, 7.8), at(9., 7.8));
    if let Ok(path) = p.build() {
        window.paint_path(path, rgb(theme::pal().term_muted));
    }
}

/// Ctrl+Shift+1…9: the agent number a key stands for, from 0. With Shift
/// held the key may arrive as the symbol above the digit.
fn agent_key(k: &str) -> Option<usize> {
    let i = ["1", "2", "3", "4", "5", "6", "7", "8", "9"].iter().position(|d| *d == k);
    i.or_else(|| ["!", "@", "#", "$", "%", "^", "&", "*", "("].iter().position(|d| *d == k))
}
