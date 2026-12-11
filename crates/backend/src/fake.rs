//! An in-memory backend for `--demo` and tests: no herdr-core, no Claude.
//! Each "program" prints a banner and echoes what you type.

use crate::{
    AttachControl, AttachOut, Attachment, BackendEvent, Control, Error, Result, SessionBackend, Size,
    StartSpec, Subscribers, TerminalId, TerminalInfo,
};
use std::collections::BTreeMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, Weak};

#[derive(Default)]
pub struct FakeBackend {
    inner: Arc<FakeInner>,
}

#[derive(Default)]
struct FakeInner {
    terms: Mutex<BTreeMap<TerminalId, FakeTerm>>,
    next: Mutex<u32>,
    subs: Subscribers,
}

struct FakeTerm {
    info: TerminalInfo,
    screen: Vec<u8>,
    viewer: Option<(u64, Sender<AttachOut>)>,
    size: Size,
}

impl FakeBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes a terminal's program end by itself, like a crash or `/exit`.
    pub fn exit(&self, id: &TerminalId, exit_code: i32) {
        self.inner.finish(id, Some(exit_code), "exited");
    }

    /// The size the program was last told about.
    pub fn size_of(&self, id: &TerminalId) -> Option<Size> {
        self.inner.terms.lock().unwrap().get(id).map(|t| t.size)
    }
}

impl FakeInner {
    fn finish(&self, id: &TerminalId, exit_code: Option<i32>, reason: &str) {
        {
            let mut terms = self.terms.lock().unwrap();
            let Some(t) = terms.get_mut(id) else { return };
            if !t.info.live {
                return;
            }
            t.info.live = false;
            t.info.exit_code = exit_code;
            if let Some((_, tx)) = t.viewer.take() {
                let _ = tx.send(AttachOut::Closed(reason.to_string()));
            }
        }
        self.subs.emit(BackendEvent::Finished { id: id.clone(), exit_code, reason: reason.to_string() });
    }

    fn output(&self, id: &TerminalId, bytes: &[u8]) {
        let mut terms = self.terms.lock().unwrap();
        let Some(t) = terms.get_mut(id) else { return };
        t.screen.extend_from_slice(bytes);
        if let Some((_, tx)) = &t.viewer {
            let _ = tx.send(AttachOut::Data(bytes.to_vec()));
        }
    }
}

impl SessionBackend for FakeBackend {
    fn start(&self, spec: StartSpec) -> Result<TerminalId> {
        if spec.argv.is_empty() {
            return Err(Error::Rpc { kind: "invalid".into(), message: "no program".into() });
        }
        let id = {
            let mut n = self.inner.next.lock().unwrap();
            *n += 1;
            TerminalId(format!("f{n}"))
        };
        let banner = format!("\x1b[1m{}\x1b[0m (fake) in {}\r\n> ", spec.argv.join(" "), spec.cwd.display());
        self.inner.terms.lock().unwrap().insert(
            id.clone(),
            FakeTerm {
                info: TerminalInfo { id: id.clone(), labels: spec.labels, cwd: spec.cwd, live: true, exit_code: None, claude: None },
                screen: banner.into_bytes(),
                viewer: None,
                size: spec.size,
            },
        );
        Ok(id)
    }

    fn list(&self) -> Result<Vec<TerminalInfo>> {
        Ok(self.inner.terms.lock().unwrap().values().map(|t| t.info.clone()).collect())
    }

    fn attach(&self, id: &TerminalId, size: Size) -> Result<Attachment> {
        let (tx, rx) = mpsc::channel();
        let mut terms = self.inner.terms.lock().unwrap();
        let t = terms.get_mut(id).ok_or_else(|| Error::Rpc { kind: "not_found".into(), message: format!("no terminal {id}") })?;
        // First paint: everything so far, like herdr-core's screen + history.
        let _ = tx.send(AttachOut::Data(t.screen.clone()));
        if !t.info.live {
            let _ = tx.send(AttachOut::Closed("exited".into()));
        }
        t.size = size;
        static VIEWERS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let viewer = VIEWERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if t.info.live {
            // A new viewer replaces the old one, as one window shows a terminal once.
            t.viewer = Some((viewer, tx));
        }
        let ctl = Arc::new(FakeAttach { inner: Arc::downgrade(&self.inner), id: id.clone(), viewer });
        Ok(Attachment::new(rx, ctl))
    }

    fn end(&self, id: &TerminalId) -> Result<()> {
        self.inner.finish(id, None, "killed");
        self.inner.terms.lock().unwrap().remove(id);
        Ok(())
    }

    fn events(&self) -> Receiver<BackendEvent> {
        self.inner.subs.add()
    }
}

struct FakeAttach {
    inner: Weak<FakeInner>,
    id: TerminalId,
    viewer: u64,
}

impl AttachControl for FakeAttach {
    fn send(&self, control: Control) {
        let Some(inner) = self.inner.upgrade() else { return };
        match control {
            Control::Input(bytes) => {
                // Echo, turning Enter into a new prompt line.
                let mut echo = Vec::new();
                for b in bytes {
                    match b {
                        b'\r' => echo.extend_from_slice(b"\r\n> "),
                        0x7f => echo.extend_from_slice(b"\x08 \x08"),
                        _ => echo.push(b),
                    }
                }
                inner.output(&self.id, &echo);
            }
            Control::Resize(size) => {
                if let Some(t) = inner.terms.lock().unwrap().get_mut(&self.id) {
                    t.size = size;
                }
            }
            Control::Credit(_) => {}
            Control::Close => {
                if let Some(t) = inner.terms.lock().unwrap().get_mut(&self.id)
                    && t.viewer.as_ref().is_some_and(|(v, _)| *v == self.viewer)
                {
                    t.viewer = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn spec() -> StartSpec {
        StartSpec {
            cwd: "/home/g/Codes/bakery".into(),
            argv: vec!["claude".into()],
            env: BTreeMap::new(),
            labels: [("app".to_string(), "codes-hq".to_string())].into(),
            size: Size { cols: 80, rows: 24 },
        }
    }

    fn text(a: &Attachment) -> String {
        let mut s = String::new();
        while let Ok(AttachOut::Data(d)) = a.recv_timeout(Duration::from_millis(20)) {
            s.push_str(&String::from_utf8_lossy(&d));
        }
        s
    }

    #[test]
    fn start_attach_and_type() {
        let b = FakeBackend::new();
        let id = b.start(spec()).unwrap();
        let a = b.attach(&id, Size { cols: 100, rows: 30 }).unwrap();
        assert!(text(&a).contains("claude\x1b[0m (fake) in /home/g/Codes/bakery"));
        a.input(b"hi\r".to_vec());
        assert_eq!(text(&a), "hi\r\n> ");
        assert_eq!(b.size_of(&id), Some(Size { cols: 100, rows: 30 }));
        a.resize(Size { cols: 90, rows: 20 });
        assert_eq!(b.size_of(&id), Some(Size { cols: 90, rows: 20 }));
    }

    #[test]
    fn detaching_keeps_the_program() {
        let b = FakeBackend::new();
        let id = b.start(spec()).unwrap();
        let a = b.attach(&id, Size { cols: 80, rows: 24 }).unwrap();
        a.input(b"one".to_vec());
        drop(a);
        assert!(b.list().unwrap()[0].live);
        // A new viewer sees what happened before.
        let a = b.attach(&id, Size { cols: 80, rows: 24 }).unwrap();
        assert!(text(&a).ends_with("> one"));
    }

    #[test]
    fn exit_closes_viewer_and_reports() {
        let b = FakeBackend::new();
        let events = b.events();
        let id = b.start(spec()).unwrap();
        let a = b.attach(&id, Size { cols: 80, rows: 24 }).unwrap();
        b.exit(&id, 3);
        let _ = text(&a);
        assert_eq!(
            events.try_recv().unwrap(),
            BackendEvent::Finished { id: id.clone(), exit_code: Some(3), reason: "exited".into() }
        );
        assert!(!b.list().unwrap()[0].live);
    }

    #[test]
    fn end_removes_it() {
        let b = FakeBackend::new();
        let events = b.events();
        let id = b.start(spec()).unwrap();
        b.end(&id).unwrap();
        assert!(b.list().unwrap().is_empty());
        assert!(matches!(events.try_recv(), Ok(BackendEvent::Finished { .. })));
        assert!(b.attach(&id, Size { cols: 1, rows: 1 }).is_err());
    }
}
