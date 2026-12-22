//! The terminal panel: one attached agent, painted cell by cell.

pub mod keys;
mod blocks;
mod paint;
pub mod select;
pub mod session;

use crate::theme;
use codes_hq_backend::{SessionBackend, Size, TerminalId};
use futures::StreamExt;
use futures::channel::mpsc as async_mpsc;
use gpui::{
    Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, EntityInputHandler, EventEmitter,
    FocusHandle, Font, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ScrollDelta, ScrollEvent, SharedString, Task, UTF16Selection, Window, canvas, div, font, prelude::*, px,
    rgb,
};
use keys::KeyAction;
use select::{Pos, Selection};
use session::Session;
use sheprd_protocol::{ClientMouseButton, ClientMouseKind, ClientMousePosition, ClientPaneInputEvent};
use sheprd_terminal::{MouseReporting, Scroll};
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Cell size and where the grid sits, written by paint and read by the
/// mouse handlers.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    pub cell_w: f32,
    pub line_h: f32,
    pub origin: Point<Pixels>,
    pub cols: u16,
    pub rows: u16,
}

/// Something the rest of the app cares about.
pub enum TermEvent {
    /// You typed into it (decides "needs you" → working).
    Typed,
    /// You clicked into it (with Agent + terminal, that pane becomes the open one).
    Focused,
}

pub struct TermView {
    session: Session,
    focus: FocusHandle,
    look: Rc<Cell<Look>>,
    selection: Option<Selection>,
    selecting: bool,
    /// IME text being composed, shown at the cursor until committed.
    marked: String,
    font: Font,
    font_size: Pixels,
    _wake: Task<()>,
}

impl EventEmitter<TermEvent> for TermView {}

impl TermView {
    pub fn new(
        backend: Arc<dyn SessionBackend>,
        terminal: TerminalId,
        font_family: SharedString,
        font_size: f32,
        cx: &mut Context<Self>,
    ) -> Self {
        let (wake_tx, mut wake_rx) = async_mpsc::unbounded::<()>();
        let pending = Arc::new(AtomicBool::new(false));
        let session = Session::attach(backend, terminal, Size { cols: 100, rows: 40 }, wake_tx, pending.clone());
        // At most one repaint request in flight, however fast output comes.
        let wake = cx.spawn(async move |this, cx| {
            while wake_rx.next().await.is_some() {
                pending.store(false, Ordering::Release);
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        Self {
            session,
            focus: cx.focus_handle(),
            look: Rc::new(Cell::new(Look::default())),
            selection: None,
            selecting: false,
            marked: String::new(),
            font: font(font_family),
            font_size: px(font_size),
            _wake: wake,
        }
    }

    /// Cut off from herdr-core, or never attached: only a new view helps.
    pub fn cut_off(&self) -> bool {
        let s = self.session.screen.lock().unwrap();
        s.error.is_some() || s.ended.as_deref() == Some("disconnected")
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    fn send(&mut self, ev: ClientPaneInputEvent, cx: &mut Context<Self>) {
        if self.session.input(&ev) {
            self.selection = None;
            cx.emit(TermEvent::Typed);
            cx.notify();
        }
    }

    fn scroll_view(&mut self, s: Scroll, cx: &mut Context<Self>) {
        self.session.screen.lock().unwrap().emu.scroll(s);
        cx.notify();
    }

    /// The selected text, from the rows on screen.
    fn selection_text(&self) -> Option<String> {
        let sel = self.selection.filter(|s| !s.is_empty())?;
        let s = self.session.screen.lock().unwrap();
        let m = s.metrics();
        let top = m.history as i64 - m.offset as i64;
        let wraps = s.emu.wrapped_rows();
        let rows = (0..s.grid.h).map(|y| (top + y as i64, s.grid.row(y), wraps.get(y as usize).copied().unwrap_or(false)));
        let text = select::selected_text(&sel, rows);
        (!text.is_empty()).then_some(text)
    }

    fn copy(&self, cx: &mut Context<Self>) {
        if let Some(text) = self.selection_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn paste(&mut self, text: Option<String>, cx: &mut Context<Self>) {
        if let Some(text) = text.filter(|t| !t.is_empty()) {
            self.send(ClientPaneInputEvent::Paste(text), cx);
        }
    }

    fn key_down(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let kitty = self.session.screen.lock().unwrap().emu.modes().kitty_keyboard;
        // While composing with an IME, keys belong to the IME.
        if !self.marked.is_empty() {
            return;
        }
        match keys::action(ev, kitty) {
            KeyAction::Text => return, // the input handler commits it
            KeyAction::Copy => self.copy(cx),
            KeyAction::Paste => {
                let text = cx.read_from_clipboard().and_then(|c| c.text());
                self.paste(text, cx);
            }
            KeyAction::ScrollPageUp => self.scroll_view(Scroll::PageUp, cx),
            KeyAction::ScrollPageDown => self.scroll_view(Scroll::PageDown, cx),
            KeyAction::ScrollTop => self.scroll_view(Scroll::Top, cx),
            KeyAction::ScrollBottom => self.scroll_view(Scroll::Bottom, cx),
            KeyAction::Raw(bytes) => {
                self.session.raw_input(bytes);
                self.selection = None;
                cx.emit(TermEvent::Typed);
                cx.notify();
            }
            KeyAction::Send(input) => self.send(input, cx),
        }
        cx.stop_propagation();
    }

    /// The cell under a window position, clamped to the grid.
    fn cell_at(&self, p: Point<Pixels>) -> (u16, u16) {
        let l = self.look.get();
        if l.cell_w <= 0.0 || l.cols == 0 {
            return (0, 0);
        }
        let x = (f32::from(p.x - l.origin.x) / l.cell_w).floor().clamp(0.0, (l.cols - 1) as f32) as u16;
        let y = (f32::from(p.y - l.origin.y) / l.line_h).floor().clamp(0.0, (l.rows.max(1) - 1) as f32) as u16;
        (x, y)
    }

    fn pos_at(&self, p: Point<Pixels>) -> (Pos, u16) {
        let (col, row) = self.cell_at(p);
        let m = self.session.screen.lock().unwrap().metrics();
        (Pos { line: m.history as i64 - m.offset as i64 + row as i64, col }, row)
    }

    /// Whether the program wants the mouse (Shift always selects instead).
    fn program_mouse(&self, shift: bool) -> MouseReporting {
        if shift {
            return MouseReporting::Off;
        }
        self.session.screen.lock().unwrap().emu.modes().mouse
    }

    fn mouse_event(&mut self, kind: ClientMouseKind, p: Point<Pixels>, lines: u16, cx: &mut Context<Self>) {
        let (column, row) = self.cell_at(p);
        let ev = ClientPaneInputEvent::Mouse {
            kind,
            position: ClientMousePosition::Cell { column, row },
            geometry: None,
            modifiers: 0,
            lines,
        };
        let _ = self.session.input(&ev);
        cx.notify();
    }

    fn mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        cx.emit(TermEvent::Focused);
        // The primary selection is an X11/Wayland thing; macOS has none.
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        if ev.button == MouseButton::Middle {
            let text = cx.read_from_primary().and_then(|c| c.text());
            self.paste(text, cx);
            return;
        }
        if ev.button != MouseButton::Left {
            return;
        }
        // Ctrl+click opens a link.
        if ev.modifiers.control {
            let (col, row) = self.cell_at(ev.position);
            let url = {
                let s = self.session.screen.lock().unwrap();
                select::link_at(s.grid.row(row), col, &s.grid.links)
            };
            if let Some(url) = url {
                cx.open_url(&url);
                return;
            }
        }
        if self.program_mouse(ev.modifiers.shift) != MouseReporting::Off {
            self.mouse_event(ClientMouseKind::Down(ClientMouseButton::Left), ev.position, 1, cx);
            return;
        }
        let (pos, row) = self.pos_at(ev.position);
        self.selection = Some(match ev.click_count {
            2 => {
                let (a, b) = select::word_at(self.session.screen.lock().unwrap().grid.row(row), pos.col);
                Selection { anchor: Pos { col: a, ..pos }, head: Pos { col: b, ..pos } }
            }
            n if n >= 3 => {
                let cols = self.look.get().cols.max(1);
                Selection { anchor: Pos { col: 0, ..pos }, head: Pos { col: cols - 1, ..pos } }
            }
            _ => Selection { anchor: pos, head: pos },
        });
        self.selecting = ev.click_count < 2;
        cx.notify();
    }

    fn mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if ev.pressed_button != Some(MouseButton::Left) {
            return;
        }
        match self.program_mouse(ev.modifiers.shift) {
            MouseReporting::Drag | MouseReporting::Motion => {
                self.mouse_event(ClientMouseKind::Drag(ClientMouseButton::Left), ev.position, 1, cx);
            }
            MouseReporting::Click => {}
            MouseReporting::Off => {
                if !self.selecting {
                    return;
                }
                let pos = self.pos_at(ev.position).0;
                if let Some(sel) = self.selection.as_mut() {
                    sel.head = pos;
                    cx.notify();
                }
            }
        }
    }

    fn mouse_up(&mut self, ev: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if ev.button != MouseButton::Left {
            return;
        }
        if self.program_mouse(ev.modifiers.shift) != MouseReporting::Off {
            self.mouse_event(ClientMouseKind::Up(ClientMouseButton::Left), ev.position, 1, cx);
            return;
        }
        self.selecting = false;
        // Linux habit: what you select is ready for middle-click paste.
        if let Some(_text) = self.selection_text() {
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            cx.write_to_primary(ClipboardItem::new_string(_text));
        } else {
            self.selection = None;
            cx.notify();
        }
    }

    fn scroll(&mut self, ev: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let line_h = self.look.get().line_h.max(1.0);
        let lines = match ev.delta {
            ScrollDelta::Lines(p) => (p.y * 3.0).round() as i32,
            ScrollDelta::Pixels(p) => (f32::from(p.y) / line_h).round() as i32,
        };
        if lines == 0 {
            return;
        }
        let (mouse, alt_scroll) = {
            let s = self.session.screen.lock().unwrap();
            let m = s.emu.modes();
            (if ev.modifiers.shift { MouseReporting::Off } else { m.mouse }, m.alt_screen && m.alternate_scroll)
        };
        if mouse != MouseReporting::Off {
            let kind = if lines > 0 { ClientMouseKind::ScrollUp } else { ClientMouseKind::ScrollDown };
            self.mouse_event(kind, ev.position, lines.unsigned_abs().min(64) as u16, cx);
        } else if alt_scroll {
            // Full-screen programs scroll with arrow keys.
            let bytes = if lines > 0 { b"\x1bOA" } else { b"\x1bOB" };
            self.session.raw_input(bytes.repeat(lines.unsigned_abs().min(64) as usize));
        } else {
            self.scroll_view(Scroll::Lines(lines), cx);
        }
    }
}

impl Render for TermView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let screen = self.session.screen.clone();
        let look = self.look.clone();
        let entity = cx.entity();
        let focus = self.focus.clone();
        let focused = self.focus.is_focused(window);
        let selection = self.selection;
        let marked = self.marked.clone();
        let font = self.font.clone();
        let font_size = self.font_size;
        let session_fit = self.session.fitter();
        let (ended, error) = {
            let s = screen.lock().unwrap();
            (s.ended.clone(), s.error.clone())
        };

        div()
            .size_full()
            .relative()
            // No fill of its own: the pane around it has the colour and the
            // rounded corners.
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_scroll(cx.listener(Self::scroll))
            .pl_3()
            .pt_2()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| {
                        let p = paint::Paint { bounds, font, font_size, focused, selection, marked };
                        let l = paint::paint(&p, &screen, &session_fit, window, cx);
                        look.set(l);
                        window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                    },
                )
                .size_full(),
            )
            .when_some(ended.or(error), |el, why| {
                el.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .px_3()
                        .py_2()
                        .bg(rgb(theme::pal().term_panel))
                        .text_color(rgb(theme::pal().term_muted))
                        .text_sm()
                        .child(format!("This session has ended ({why}).")),
                )
            })
    }
}

impl EntityInputHandler for TermView {
    fn text_for_range(&mut self, range: Range<usize>, adjusted: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let text: Vec<u16> = self.marked.encode_utf16().collect();
        let range = range.start.min(text.len())..range.end.min(text.len());
        *adjusted = Some(range.clone());
        Some(String::from_utf16_lossy(&text[range]))
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let end = self.marked.encode_utf16().count();
        Some(UTF16Selection { range: end..end, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.marked.is_empty()).then(|| 0..self.marked.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.marked.is_empty() {
            self.marked.clear();
            cx.notify();
        }
    }

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.marked.clear();
        if !text.is_empty() {
            self.send(ClientPaneInputEvent::TextCommit(text.into()), cx);
        }
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked = text.into();
        cx.notify();
    }

    /// The cursor's cell, so an IME's candidate window opens beside it.
    fn bounds_for_range(&mut self, _: Range<usize>, _: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let l = self.look.get();
        let cur = self.session.screen.lock().unwrap().grid.cursor.clone()?;
        Some(Bounds::new(
            l.origin + gpui::point(px(l.cell_w * cur.x as f32), px(l.line_h * cur.y as f32)),
            gpui::size(px(l.cell_w), px(l.line_h)),
        ))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

/// Lets paint resize the session without borrowing the view.
pub type Fitter = Rc<dyn Fn(Size)>;
