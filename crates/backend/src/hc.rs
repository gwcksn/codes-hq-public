//! A small herdr-core client: framed mode, credit and reconnect.
//! Protocol: docs/reference/herdr-core-api.upstream.md. Sheprd's
//! `sheprd-core-client` was the reference; this is our own, smaller one.
//!
//! Threads per connection: a writer (drains a queue of frames, so callers
//! never block on the socket) and a reader (routes replies, stream bytes and
//! events). One supervisor thread reconnects when a connection dies.

use crate::frame::{self, CLOSE, CREDIT, DATA, Lines, RESIZE};
use crate::{
    AttachControl, AttachOut, Attachment, BackendEvent, Control, Error, Result, SessionBackend, Size,
    StartSpec, Subscribers, TerminalId, TerminalInfo,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

const CALL_TIMEOUT: Duration = Duration::from_secs(15);
/// Frames that arrive for a channel before we know it (an attach reply and
/// its first paint can race), kept until it's registered.
const MAX_ORPHAN_BYTES: usize = 8 << 20;
const HISTORY_LINES: u32 = 2000;

pub struct HcBackend {
    inner: Arc<Inner>,
}

struct Inner {
    session: String,
    labels: BTreeMap<String, String>,
    conn: Mutex<Option<Arc<Conn>>>,
    subs: Subscribers,
    stopping: AtomicBool,
}

/// One live connection. A reconnect makes a new one.
struct Conn {
    out: Sender<Vec<u8>>,
    pending: Mutex<HashMap<u64, Sender<Result<Value>>>>,
    streams: Mutex<Streams>,
    next_id: AtomicU64,
    alive: AtomicBool,
}

#[derive(Default)]
struct Streams {
    attach: HashMap<u32, Sender<AttachOut>>,
    events: Option<u32>,
    lines: Lines,
    /// Channels we closed: their late frames are dropped.
    closed: HashSet<u32>,
    orphans: HashMap<u32, Vec<(u8, Vec<u8>)>>,
    orphan_bytes: usize,
}

fn socket_path(session: &str) -> PathBuf {
    if let Some(p) = std::env::var_os("HC_SOCKET") {
        return p.into();
    }
    // macOS has no runtime dir: there the core keeps its socket in its state
    // dir, `~/.local/state/herdr-core/<session>/<session>.sock`.
    #[cfg(target_os = "macos")]
    if std::env::var_os("XDG_RUNTIME_DIR").is_none() {
        let state = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")));
        if let Some(state) = state {
            return state.join("herdr-core").join(session).join(format!("{session}.sock"));
        }
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    dir.join("herdr-core").join(format!("{session}.sock"))
}

impl HcBackend {
    /// Connects to the herdr-core session `session` (we use `codes-hq`),
    /// starting the core if nothing answers. Only terminals carrying all of
    /// `labels` are listed and reported.
    pub fn connect(session: &str, labels: BTreeMap<String, String>) -> Result<Self> {
        let inner = Arc::new(Inner {
            session: session.to_string(),
            labels,
            conn: Mutex::new(None),
            subs: Subscribers::default(),
            stopping: AtomicBool::new(false),
        });
        let (conn, died) = open(&inner)?;
        *inner.conn.lock().unwrap() = Some(conn);
        let weak = Arc::downgrade(&inner);
        std::thread::Builder::new()
            .name("hc-supervisor".into())
            .spawn(move || supervise(weak, died))
            .map_err(|e| Error::Unavailable(e.to_string()))?;
        Ok(Self { inner })
    }

    fn conn(&self) -> Result<Arc<Conn>> {
        self.inner.conn.lock().unwrap().clone().filter(|c| c.alive.load(Ordering::Acquire)).ok_or(Error::Disconnected)
    }

    fn call(&self, method: &str, params: Value) -> Result<Value> {
        self.conn()?.call(method, params)
    }
}

impl Drop for HcBackend {
    fn drop(&mut self) {
        self.inner.stopping.store(true, Ordering::Release);
    }
}

/// Connects, says hello, starts the threads and subscribes to events.
/// `died` fires when the reader stops.
fn open(inner: &Arc<Inner>) -> Result<(Arc<Conn>, Receiver<()>)> {
    let path = socket_path(&inner.session);
    let stream = match UnixStream::connect(&path) {
        Ok(s) => s,
        Err(_) => {
            start_core(&inner.session)?;
            UnixStream::connect(&path).map_err(|e| Error::Unavailable(format!("{}: {e}", path.display())))?
        }
    };
    let mut reader = BufReader::new(stream.try_clone().map_err(io_err)?);
    let mut writer = stream;

    // Plain mode: one JSON line each way. After the reply, everything is framed.
    let hello = json!({"jsonrpc": "2.0", "id": 0, "method": "hello", "params": {"framed": true}});
    writer.write_all(format!("{hello}\n").as_bytes()).map_err(io_err)?;
    let mut line = String::new();
    reader.read_line(&mut line).map_err(io_err)?;
    let reply: Value = serde_json::from_str(&line).map_err(|e| Error::Protocol(format!("hello: {e}")))?;
    if let Some(err) = reply.get("error") {
        return Err(rpc_error(err));
    }
    if reply["result"]["framed"] != json!(true) {
        return Err(Error::Protocol("core did not switch to framed mode".into()));
    }

    let (out_tx, out_rx) = mpsc::channel::<Vec<u8>>();
    let conn = Arc::new(Conn {
        out: out_tx,
        pending: Mutex::new(HashMap::new()),
        streams: Mutex::new(Streams::default()),
        next_id: AtomicU64::new(1),
        alive: AtomicBool::new(true),
    });

    std::thread::Builder::new()
        .name("hc-writer".into())
        .spawn(move || {
            for bytes in out_rx {
                if writer.write_all(&bytes).is_err() {
                    break;
                }
            }
            let _ = writer.shutdown(std::net::Shutdown::Both);
        })
        .map_err(io_err)?;

    let (died_tx, died_rx) = mpsc::channel();
    {
        let conn = conn.clone();
        let weak = Arc::downgrade(inner);
        std::thread::Builder::new()
            .name("hc-reader".into())
            .spawn(move || {
                read_loop(&conn, &weak, &mut reader);
                conn.shut_down();
                let _ = died_tx.send(());
            })
            .map_err(io_err)?;
    }

    let sub = conn.call("events.subscribe", json!({"labels": inner.labels}))?;
    let ch = sub["channel"].as_u64().ok_or_else(|| Error::Protocol("subscribe gave no channel".into()))? as u32;
    let early = {
        let mut s = conn.streams.lock().unwrap();
        s.events = Some(ch);
        s.take_orphans(ch)
    };
    for (kind, payload) in early {
        conn.on_events_frame(kind, &payload, inner);
    }
    Ok((conn, died_rx))
}

fn start_core(session: &str) -> Result<()> {
    let out = Command::new("herdr-core")
        .args(["server", "start", "--json"])
        .env("HC_SESSION", session)
        .output()
        .map_err(|e| Error::Unavailable(format!("could not run herdr-core: {e}")))?;
    if !out.status.success() {
        return Err(Error::Unavailable(String::from_utf8_lossy(&out.stderr).trim().to_string()));
    }
    Ok(())
}

/// Waits for the connection to die, then reconnects with back-off.
fn supervise(inner: Weak<Inner>, mut died: Receiver<()>) {
    loop {
        let _ = died.recv();
        let Some(me) = inner.upgrade() else { return };
        if me.stopping.load(Ordering::Acquire) {
            return;
        }
        me.subs.emit(BackendEvent::Disconnected);
        drop(me);
        let mut delay = Duration::from_millis(250);
        loop {
            std::thread::sleep(delay);
            let Some(me) = inner.upgrade() else { return };
            if me.stopping.load(Ordering::Acquire) {
                return;
            }
            match open(&me) {
                Ok((conn, d)) => {
                    // No list is not an empty list: the office would drop everyone.
                    let terminals = loop {
                        match conn.list(&me.labels) {
                            Ok(t) => break Some(t),
                            Err(_) if conn.alive.load(Ordering::Acquire) => std::thread::sleep(delay),
                            Err(_) => break None,
                        }
                    };
                    let Some(terminals) = terminals else { continue };
                    *me.conn.lock().unwrap() = Some(conn);
                    me.subs.emit(BackendEvent::Resync { terminals });
                    died = d;
                    break;
                }
                Err(_) => delay = (delay * 2).min(Duration::from_secs(5)),
            }
        }
    }
}

fn read_loop(conn: &Arc<Conn>, inner: &Weak<Inner>, reader: &mut BufReader<UnixStream>) {
    while let Ok((ch, kind, payload)) = frame::read(reader) {
        if ch == 0 {
            if kind == DATA {
                conn.on_reply(&payload);
            }
            continue;
        }
        let mut s = conn.streams.lock().unwrap();
        if let Some(tx) = s.attach.get(&ch) {
            match kind {
                DATA => {
                    // The viewer may be gone already; its Drop sent CLOSE.
                    let _ = tx.send(AttachOut::Data(payload));
                }
                CLOSE => {
                    let _ = tx.send(AttachOut::Closed(close_reason(&payload)));
                    s.attach.remove(&ch);
                }
                _ => {}
            }
        } else if s.events == Some(ch) {
            drop(s);
            let Some(inner) = inner.upgrade() else { return };
            conn.on_events_frame(kind, &payload, &inner);
        } else if !s.closed.contains(&ch) {
            s.keep_orphan(ch, kind, payload);
        }
    }
}

fn close_reason(payload: &[u8]) -> String {
    let v: Value = serde_json::from_slice(payload).unwrap_or(Value::Null);
    match (v["reason"].as_str(), v["exit_code"].as_i64()) {
        (Some(r), Some(code)) => format!("{r} ({code})"),
        (Some(r), None) => r.to_string(),
        _ => "closed".to_string(),
    }
}

impl Streams {
    fn keep_orphan(&mut self, ch: u32, kind: u8, payload: Vec<u8>) {
        if self.orphan_bytes + payload.len() > MAX_ORPHAN_BYTES {
            return;
        }
        self.orphan_bytes += payload.len();
        self.orphans.entry(ch).or_default().push((kind, payload));
    }

    fn take_orphans(&mut self, ch: u32) -> Vec<(u8, Vec<u8>)> {
        let frames = self.orphans.remove(&ch).unwrap_or_default();
        self.orphan_bytes -= frames.iter().map(|f| f.1.len()).sum::<usize>();
        frames
    }
}

impl Conn {
    fn send_frame(&self, ch: u32, kind: u8, payload: &[u8]) {
        let _ = self.out.send(frame::encode(ch, kind, payload));
    }

    fn call(&self, method: &str, params: Value) -> Result<Value> {
        if !self.alive.load(Ordering::Acquire) {
            return Err(Error::Disconnected);
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        self.pending.lock().unwrap().insert(id, tx);
        let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.send_frame(0, DATA, msg.to_string().as_bytes());
        match rx.recv_timeout(CALL_TIMEOUT) {
            Ok(r) => r,
            Err(_) => {
                self.pending.lock().unwrap().remove(&id);
                Err(Error::Disconnected)
            }
        }
    }

    fn on_reply(&self, payload: &[u8]) {
        let Ok(v) = serde_json::from_slice::<Value>(payload) else { return };
        let Some(id) = v.get("id").and_then(Value::as_u64) else { return };
        let Some(tx) = self.pending.lock().unwrap().remove(&id) else { return };
        let _ = tx.send(match v.get("error") {
            Some(err) => Err(rpc_error(err)),
            None => Ok(v["result"].clone()),
        });
    }

    fn on_events_frame(&self, kind: u8, payload: &[u8], inner: &Inner) {
        if kind != DATA {
            return;
        }
        // We consume events at once, so give the credit straight back.
        if let Some(ch) = self.streams.lock().unwrap().events {
            self.send_frame(ch, CREDIT, &(payload.len() as u32).to_le_bytes());
        }
        let lines = self.streams.lock().unwrap().lines.push(payload);
        for line in lines {
            let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
            if let Some(ev) = parse_event(&v) {
                inner.subs.emit(ev);
            }
        }
    }

    fn list(&self, labels: &BTreeMap<String, String>) -> Result<Vec<TerminalInfo>> {
        let r = self.call("terminal.list", json!({"labels": labels, "all": true}))?;
        let all = r["terminals"].as_array().ok_or_else(|| Error::Protocol("list gave no terminals".into()))?;
        Ok(all.iter().filter_map(terminal_info).collect())
    }

    /// The reader stopped: fail calls in flight and close every stream.
    fn shut_down(&self) {
        self.alive.store(false, Ordering::Release);
        for (_, tx) in self.pending.lock().unwrap().drain() {
            let _ = tx.send(Err(Error::Disconnected));
        }
        let mut s = self.streams.lock().unwrap();
        for (_, tx) in s.attach.drain() {
            let _ = tx.send(AttachOut::Closed("disconnected".into()));
        }
    }
}

fn parse_event(v: &Value) -> Option<BackendEvent> {
    let params = &v["params"];
    match v["method"].as_str()? {
        "event" => {
            let id = TerminalId(params["terminal"].as_str()?.to_string());
            let data = &params["data"];
            match params["type"].as_str()? {
                "finished" => Some(BackendEvent::Finished {
                    id,
                    exit_code: data["exit_code"].as_i64().map(|c| c as i32),
                    reason: data["reason"].as_str().unwrap_or("exited").to_string(),
                }),
                "lost" => Some(BackendEvent::Lost { id }),
                "status" => Some(BackendEvent::Claude { id, status: claude_status(&data["status"]) }),
                _ => None,
            }
        }
        "missed" => Some(BackendEvent::Resync {
            terminals: params["terminals"].as_array()?.iter().filter_map(terminal_info).collect(),
        }),
        _ => None,
    }
}

fn terminal_info(t: &Value) -> Option<TerminalInfo> {
    Some(TerminalInfo {
        id: TerminalId(t["address"].as_str()?.to_string()),
        labels: serde_json::from_value(t["labels"].clone()).unwrap_or_default(),
        cwd: t["cwd"].as_str().unwrap_or_default().into(),
        live: t["state"] == "live",
        exit_code: t["exit_code"].as_i64().map(|c| c as i32),
        claude: claude_status(&t["status"]),
    })
}

/// A 7501 status (`{app, state}` or null) when Claude Code reported it.
fn claude_status(status: &Value) -> Option<String> {
    (status["app"] == "claude-code").then(|| status["state"].as_str().map(str::to_string)).flatten()
}

fn rpc_error(err: &Value) -> Error {
    Error::Rpc {
        kind: err["data"]["kind"].as_str().unwrap_or("error").to_string(),
        message: err["message"].as_str().unwrap_or("herdr-core error").to_string(),
    }
}

fn io_err(e: std::io::Error) -> Error {
    Error::Unavailable(e.to_string())
}

/// Sends an attachment's input, resizes and credit on its channel.
struct HcAttach {
    conn: Weak<Conn>,
    ch: u32,
    closed: AtomicBool,
}

impl AttachControl for HcAttach {
    fn send(&self, control: Control) {
        let Some(conn) = self.conn.upgrade() else { return };
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        match control {
            Control::Input(bytes) => conn.send_frame(self.ch, DATA, &bytes),
            Control::Resize(s) => conn.send_frame(self.ch, RESIZE, &frame::resize_payload(s.cols, s.rows)),
            Control::Credit(n) => conn.send_frame(self.ch, CREDIT, &n.to_le_bytes()),
            Control::Close => {
                self.closed.store(true, Ordering::Release);
                {
                    let mut s = conn.streams.lock().unwrap();
                    s.attach.remove(&self.ch);
                    s.closed.insert(self.ch);
                }
                conn.send_frame(self.ch, CLOSE, &[]);
            }
        }
    }
}

impl SessionBackend for HcBackend {
    fn start(&self, spec: StartSpec) -> Result<TerminalId> {
        let r = self.call(
            "terminal.run",
            json!({
                "argv": spec.argv,
                "cwd": spec.cwd,
                "env": spec.env,
                "labels": spec.labels,
                "no_parent": true,
                "size": {"cols": spec.size.cols, "rows": spec.size.rows},
            }),
        )?;
        Ok(TerminalId(
            r["address"].as_str().ok_or_else(|| Error::Protocol("run gave no address".into()))?.to_string(),
        ))
    }

    fn list(&self) -> Result<Vec<TerminalInfo>> {
        self.conn()?.list(&self.inner.labels)
    }

    fn attach(&self, id: &TerminalId, size: Size) -> Result<Attachment> {
        let conn = self.conn()?;
        let r = conn.call(
            "terminal.attach",
            json!({"terminal": id.0, "cols": size.cols, "rows": size.rows, "history": HISTORY_LINES}),
        )?;
        let ch = r["channel"].as_u64().ok_or_else(|| Error::Protocol("attach gave no channel".into()))? as u32;
        let (tx, rx) = mpsc::channel();
        {
            // Register, then hand over anything that raced ahead of the reply.
            let mut s = conn.streams.lock().unwrap();
            let mut open = true;
            for (kind, payload) in s.take_orphans(ch) {
                match kind {
                    DATA => {
                        let _ = tx.send(AttachOut::Data(payload));
                    }
                    CLOSE => {
                        let _ = tx.send(AttachOut::Closed(close_reason(&payload)));
                        open = false;
                    }
                    _ => {}
                }
            }
            if open {
                s.attach.insert(ch, tx);
            }
        }
        let ctl = Arc::new(HcAttach { conn: Arc::downgrade(&conn), ch, closed: AtomicBool::new(false) });
        Ok(Attachment::new(rx, ctl))
    }

    fn end(&self, id: &TerminalId) -> Result<()> {
        // Killing a program that already ended is fine: remove it anyway.
        match self.call("terminal.kill", json!({"terminal": id.0})) {
            Ok(_) | Err(Error::Rpc { .. }) => {}
            Err(e) => return Err(e),
        }
        match self.call("terminal.rm", json!({"terminal": id.0})) {
            Ok(_) => Ok(()),
            Err(Error::Rpc { kind, .. }) if kind == "not_found" => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn events(&self) -> Receiver<BackendEvent> {
        self.inner.subs.add()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finished_event() {
        let v = json!({"jsonrpc":"2.0","method":"event","params":{"seq":4,"type":"finished","terminal":"t7","data":{"reason":"exited","exit_code":0,"signal":null,"finished_ms":1}}});
        assert_eq!(
            parse_event(&v),
            Some(BackendEvent::Finished { id: TerminalId("t7".into()), exit_code: Some(0), reason: "exited".into() })
        );
    }

    #[test]
    fn lost_and_missed_events() {
        let lost = json!({"method":"event","params":{"seq":1,"type":"lost","terminal":"t2","data":{}}});
        assert_eq!(parse_event(&lost), Some(BackendEvent::Lost { id: TerminalId("t2".into()) }));
        let missed = json!({"method":"missed","params":{"seq":9,"terminals":[{"address":"t3","state":"live","cwd":"/a","labels":{"app":"codes-hq"}}]}});
        let Some(BackendEvent::Resync { terminals }) = parse_event(&missed) else { panic!() };
        assert_eq!(terminals[0].id.0, "t3");
        assert!(terminals[0].live);
        assert_eq!(terminals[0].labels["app"], "codes-hq");
    }

    #[test]
    fn claude_status_events() {
        let ev = |status: Value| json!({"method":"event","params":{"seq":1,"type":"status","terminal":"t2","data":{"status":status,"records":{},"reported":true}}});
        let id = TerminalId("t2".into());
        assert_eq!(
            parse_event(&ev(json!({"app":"claude-code","state":"working"}))),
            Some(BackendEvent::Claude { id: id.clone(), status: Some("working".into()) })
        );
        assert_eq!(parse_event(&ev(Value::Null)), Some(BackendEvent::Claude { id: id.clone(), status: None }));
        assert_eq!(parse_event(&ev(json!({"app":"other","state":"working"}))), Some(BackendEvent::Claude { id, status: None }));
        let t = json!({"address":"t3","state":"live","cwd":"/a","status":{"app":"claude-code","state":"idle"}});
        assert_eq!(terminal_info(&t).unwrap().claude.as_deref(), Some("idle"));
    }

    #[test]
    fn other_events_are_ignored() {
        let v = json!({"method":"event","params":{"seq":1,"type":"title","terminal":"t2","data":{"title":"x"}}});
        assert_eq!(parse_event(&v), None);
        assert_eq!(parse_event(&json!({"method":"heartbeat","params":{"seq":1}})), None);
    }

    #[test]
    fn close_reasons() {
        assert_eq!(close_reason(br#"{"reason":"exited","exit_code":0,"signal":null}"#), "exited (0)");
        assert_eq!(close_reason(b""), "closed");
    }

    #[test]
    fn orphans_are_bounded_and_handed_over() {
        let mut s = Streams::default();
        s.keep_orphan(5, DATA, vec![1; 10]);
        s.keep_orphan(5, DATA, vec![2; MAX_ORPHAN_BYTES]);
        assert_eq!(s.take_orphans(5), vec![(DATA, vec![1; 10])]);
        assert_eq!(s.orphan_bytes, 0);
    }
}
