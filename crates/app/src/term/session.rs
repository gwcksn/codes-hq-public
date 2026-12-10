//! One attached terminal: a background thread reads herdr-core's output and
//! feeds the emulator; the UI paints from the shared screen copy.

use codes_hq_backend::{AttachControl, AttachOut, Control, SessionBackend, Size, TerminalId};
use futures::channel::mpsc as async_mpsc;
use sheprd_protocol::{CellData, ClientPaneInputEvent, CursorState};
use sheprd_terminal::{Damage, Emulator, Scroll, ScrollMetrics};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Output is fed in slices this big, letting go of the lock in between, so
/// a flood never keeps the painter waiting for long.
const FEED_SLICE: usize = 16 * 1024;
const SCROLLBACK: usize = 10_000;

/// The UI's copy of the screen, updated from `take_damage`.
#[derive(Default)]
pub struct Grid {
    pub cells: Vec<CellData>,
    pub w: u16,
    pub h: u16,
    pub cursor: Option<CursorState>,
    /// The hyperlink table cells index into (OSC 8).
    pub links: Vec<String>,
}

impl Grid {
    pub fn row(&self, y: u16) -> &[CellData] {
        let w = self.w as usize;
        let start = (y as usize * w).min(self.cells.len());
        &self.cells[start..(start + w).min(self.cells.len())]
    }

    /// Applies what changed. Returns whether anything did.
    pub fn apply(&mut self, damage: Damage) -> bool {
        match damage {
            Damage::Full(f) => {
                *self = Grid { cells: f.cells, w: f.width, h: f.height, cursor: f.cursor, links: f.hyperlinks };
                true
            }
            Damage::Rows { rows, cursor } => {
                let any = !rows.is_empty() || self.cursor != cursor;
                let w = self.w as usize;
                for r in rows {
                    let start = r.y as usize * w + r.x as usize;
                    for (i, cell) in r.cells.into_iter().enumerate() {
                        if let Some(slot) = self.cells.get_mut(start + i) {
                            *slot = cell;
                        }
                    }
                }
                self.cursor = cursor;
                any
            }
        }
    }
}

pub struct Screen {
    pub emu: Emulator,
    pub grid: Grid,
    pub size: Size,
    /// Why the stream ended, once it has.
    pub ended: Option<String>,
    pub error: Option<String>,
}

impl Screen {
    /// Brings the grid up to date with the emulator.
    pub fn sync(&mut self) -> bool {
        let damage = self.emu.take_damage();
        self.grid.apply(damage)
    }

    pub fn metrics(&self) -> ScrollMetrics {
        self.emu.scroll_metrics()
    }
}

/// Owned by the terminal view. Dropping it detaches; the agent keeps running.
pub struct Session {
    pub screen: Arc<Mutex<Screen>>,
    ctl: Arc<Mutex<Option<Arc<dyn AttachControl>>>>,
    detached: Arc<AtomicBool>,
}

impl Session {
    /// Attaches on a background thread. `wake` is sent at most once until
    /// the UI clears `pending`, however much output arrives.
    pub fn attach(
        backend: Arc<dyn SessionBackend>,
        terminal: TerminalId,
        size: Size,
        wake: async_mpsc::UnboundedSender<()>,
        pending: Arc<AtomicBool>,
    ) -> Self {
        let screen = Arc::new(Mutex::new(Screen {
            emu: Emulator::new(sheprd_terminal::Size::new(size.cols, size.rows).expect("valid size"), SCROLLBACK),
            grid: Grid::default(),
            size,
            ended: None,
            error: None,
        }));
        let ctl: Arc<Mutex<Option<Arc<dyn AttachControl>>>> = Arc::new(Mutex::new(None));
        let detached = Arc::new(AtomicBool::new(false));
        {
            let screen = screen.clone();
            let ctl = ctl.clone();
            let detached = detached.clone();
            std::thread::Builder::new()
                .name(format!("term-{terminal}"))
                .spawn(move || {
                    let wake_ui = || {
                        if !pending.swap(true, Ordering::AcqRel) {
                            let _ = wake.unbounded_send(());
                        }
                    };
                    let attachment = match backend.attach(&terminal, size) {
                        Ok(a) => a,
                        Err(e) => {
                            screen.lock().unwrap().error = Some(e.to_string());
                            wake_ui();
                            return;
                        }
                    };
                    let control = attachment.controller();
                    {
                        // The view may have been resized while we attached.
                        let s = screen.lock().unwrap();
                        if s.size != size {
                            control.send(Control::Resize(s.size));
                        }
                    }
                    {
                        // Publish the control under the lock Drop takes, so
                        // either Drop sees it or we see `detached`.
                        let mut slot = ctl.lock().unwrap();
                        if detached.load(Ordering::Acquire) {
                            return; // dropping `attachment` detaches
                        }
                        *slot = Some(control.clone());
                    }
                    while let Some(out) = attachment.recv() {
                        match out {
                            AttachOut::Data(bytes) => {
                                for slice in bytes.chunks(FEED_SLICE) {
                                    let replies = {
                                        let mut s = screen.lock().unwrap();
                                        s.emu.feed(slice);
                                        s.emu.take_replies()
                                    };
                                    if !replies.is_empty() {
                                        control.send(Control::Input(replies));
                                    }
                                }
                                wake_ui();
                            }
                            AttachOut::Closed(why) => {
                                screen.lock().unwrap().ended = Some(why);
                                wake_ui();
                                break;
                            }
                        }
                    }
                    *ctl.lock().unwrap() = None;
                })
                .expect("spawn terminal reader");
        }
        Self { screen, ctl, detached }
    }

    fn control(&self, c: Control) {
        if let Some(ctl) = self.ctl.lock().unwrap().as_ref() {
            ctl.send(c);
        }
    }

    /// Encodes an input event under the program's current modes and sends it.
    /// Returns whether anything was sent.
    pub fn input(&self, ev: &ClientPaneInputEvent) -> bool {
        let bytes = {
            let mut s = self.screen.lock().unwrap();
            if s.ended.is_some() {
                return false;
            }
            s.emu.scroll(Scroll::Bottom);
            s.emu.encode(ev)
        };
        if bytes.is_empty() {
            return false;
        }
        self.control(Control::Input(bytes));
        true
    }

    pub fn raw_input(&self, bytes: Vec<u8>) {
        self.screen.lock().unwrap().emu.scroll(Scroll::Bottom);
        self.control(Control::Input(bytes));
    }

    /// A resize function for paint, which can't borrow the view.
    pub fn fitter(&self) -> crate::term::Fitter {
        let screen = self.screen.clone();
        let ctl = self.ctl.clone();
        std::rc::Rc::new(move |size: Size| {
            let mut s = screen.lock().unwrap();
            if s.size == size {
                return;
            }
            s.size = size;
            if let Ok(sz) = sheprd_terminal::Size::new(size.cols, size.rows) {
                s.emu.resize(sz);
            }
            drop(s);
            if let Some(c) = ctl.lock().unwrap().as_ref() {
                c.send(Control::Resize(size));
            }
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Detach: the reader thread then ends by itself.
        let slot = self.ctl.lock().unwrap();
        self.detached.store(true, Ordering::Release);
        if let Some(ctl) = slot.as_ref() {
            ctl.send(Control::Close);
        }
    }
}
