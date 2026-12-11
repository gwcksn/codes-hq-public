//! Terminals that outlive the app. Only this crate knows herdr-core exists;
//! everything else uses [`SessionBackend`].
//!
//! Every call may block (a socket round trip), so call them from a
//! background thread and send results to the UI over a channel.

mod fake;
mod frame;
mod hc;

pub use fake::FakeBackend;
pub use hc::HcBackend;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TerminalId(pub String);

impl std::fmt::Display for TerminalId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartSpec {
    pub cwd: PathBuf,
    pub argv: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub labels: BTreeMap<String, String>,
    pub size: Size,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalInfo {
    pub id: TerminalId,
    pub labels: BTreeMap<String, String>,
    pub cwd: PathBuf,
    /// The program is still running.
    pub live: bool,
    pub exit_code: Option<i32>,
    /// Claude Code's own status word (`idle`, `working`, `done`, `blocked`, …)
    /// while it runs in this terminal, from its OSC 7501 reports. `None`
    /// when nothing, or another program, reported (D36).
    pub claude: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackendEvent {
    /// The program ended (exited, killed, …).
    Finished { id: TerminalId, exit_code: Option<i32>, reason: String },
    /// The program was lost (its holder died); herdr-core may restart it.
    Lost { id: TerminalId },
    /// Claude Code's status in a terminal changed (D36): its word, or `None`
    /// once it stopped reporting (it exited, or was killed). herdr-core
    /// clears the status when the program goes.
    Claude { id: TerminalId, status: Option<String> },
    /// The connection to herdr-core broke. Attachments were closed.
    Disconnected,
    /// Connected again, or events were missed. `terminals` is the fresh
    /// truth: compare it with what you had.
    Resync { terminals: Vec<TerminalInfo> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// herdr-core is not installed or would not start (SPEC §13).
    Unavailable(String),
    /// The connection is down; it reconnects by itself.
    Disconnected,
    /// herdr-core said no. `kind` is its stable error kind (`not_found`, …).
    Rpc { kind: String, message: String },
    Protocol(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unavailable(m) => write!(f, "herdr-core is not available: {m}"),
            Error::Disconnected => write!(f, "lost the connection to herdr-core"),
            Error::Rpc { kind, message } => write!(f, "{message} ({kind})"),
            Error::Protocol(m) => write!(f, "herdr-core protocol error: {m}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

pub trait SessionBackend: Send + Sync {
    fn start(&self, spec: StartSpec) -> Result<TerminalId>;
    /// Our terminals, finished ones too. Used at startup to re-attach.
    fn list(&self) -> Result<Vec<TerminalInfo>>;
    /// Shows a terminal: its screen first, then live output.
    fn attach(&self, id: &TerminalId, size: Size) -> Result<Attachment>;
    /// Ends the program and forgets the terminal.
    fn end(&self, id: &TerminalId) -> Result<()>;
    /// A new receiver of every [`BackendEvent`] from now on.
    fn events(&self) -> Receiver<BackendEvent>;
}

/// What an attachment receives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachOut {
    /// Raw program output, for the terminal emulator.
    Data(Vec<u8>),
    /// The stream is over: the program ended, or the connection broke.
    Closed(String),
}

/// What an attachment sends back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control {
    Input(Vec<u8>),
    Resize(Size),
    /// Bytes we consumed: herdr-core sends more only as we take them.
    Credit(u32),
    Close,
}

pub trait AttachControl: Send + Sync {
    fn send(&self, control: Control);
}

/// A live view of one terminal. Dropping it detaches; the program keeps
/// running.
pub struct Attachment {
    rx: Receiver<AttachOut>,
    ctl: Arc<dyn AttachControl>,
}

impl Attachment {
    pub fn new(rx: Receiver<AttachOut>, ctl: Arc<dyn AttachControl>) -> Self {
        Self { rx, ctl }
    }

    /// Waits for output. Taking it gives its credit back.
    pub fn recv(&self) -> Option<AttachOut> {
        let out = self.rx.recv().ok()?;
        self.credit(&out);
        Some(out)
    }

    pub fn recv_timeout(&self, timeout: Duration) -> std::result::Result<AttachOut, RecvTimeoutError> {
        let out = self.rx.recv_timeout(timeout)?;
        self.credit(&out);
        Ok(out)
    }

    pub fn try_recv(&self) -> Option<AttachOut> {
        let out = self.rx.try_recv().ok()?;
        self.credit(&out);
        Some(out)
    }

    fn credit(&self, out: &AttachOut) {
        if let AttachOut::Data(d) = out
            && !d.is_empty()
        {
            self.ctl.send(Control::Credit(d.len() as u32));
        }
    }

    /// Keys and pasted text, already encoded for the program.
    pub fn input(&self, bytes: Vec<u8>) {
        self.ctl.send(Control::Input(bytes));
    }

    pub fn resize(&self, size: Size) {
        self.ctl.send(Control::Resize(size));
    }

    /// A handle for sending input from another thread than the reader.
    pub fn controller(&self) -> Arc<dyn AttachControl> {
        self.ctl.clone()
    }
}

impl Drop for Attachment {
    fn drop(&mut self) {
        self.ctl.send(Control::Close);
    }
}

/// Fan-out of backend events to every `events()` receiver.
#[derive(Default)]
pub(crate) struct Subscribers(std::sync::Mutex<Vec<std::sync::mpsc::Sender<BackendEvent>>>);

impl Subscribers {
    pub(crate) fn add(&self) -> Receiver<BackendEvent> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.0.lock().unwrap().push(tx);
        rx
    }

    pub(crate) fn emit(&self, ev: BackendEvent) {
        self.0.lock().unwrap().retain(|tx| tx.send(ev.clone()).is_ok());
    }
}
