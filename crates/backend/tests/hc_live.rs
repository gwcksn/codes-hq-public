//! Against a real herdr-core, in its own session `codes-hq-test`.
//! Run with: cargo test -p codes-hq-backend --test hc_live -- --ignored --test-threads=1

use codes_hq_backend::{AttachOut, Attachment, BackendEvent, HcBackend, SessionBackend, Size, StartSpec};
use std::collections::BTreeMap;
use std::process::Command;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

const SESSION: &str = "codes-hq-test";

fn labels() -> BTreeMap<String, String> {
    [("app".to_string(), "codes-hq-test".to_string())].into()
}

fn hc(args: &[&str]) {
    let _ = Command::new("hc").args(args).env("HC_SESSION", SESSION).output();
}

fn read_until(a: &Attachment, needle: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut seen = String::new();
    while Instant::now() < deadline {
        match a.recv_timeout(Duration::from_millis(200)) {
            Ok(AttachOut::Data(d)) => {
                seen.push_str(&String::from_utf8_lossy(&d));
                if seen.contains(needle) {
                    return seen;
                }
            }
            Ok(AttachOut::Closed(why)) => panic!("closed ({why}) before {needle:?}; saw {seen:?}"),
            Err(_) => {}
        }
    }
    panic!("no {needle:?} in {seen:?}");
}

fn wait_event(rx: &Receiver<BackendEvent>, want: impl Fn(&BackendEvent) -> bool) -> BackendEvent {
    let deadline = Instant::now() + Duration::from_secs(15);
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        if let Ok(ev) = rx.recv_timeout(left)
            && want(&ev)
        {
            return ev;
        }
    }
    panic!("event did not arrive");
}

#[test]
#[ignore = "needs herdr-core"]
fn run_attach_type_finish() {
    let b = HcBackend::connect(SESSION, labels()).expect("connect");
    let events = b.events();
    let id = b
        .start(StartSpec {
            cwd: std::env::temp_dir(),
            argv: vec!["sh".into(), "-c".into(), "echo hello-$CODES_HQ_AGENT; read x; echo got:$x; exit 4".into()],
            env: [("CODES_HQ_AGENT".to_string(), "t1".to_string())].into(),
            labels: labels(),
            size: Size { cols: 80, rows: 24 },
        })
        .expect("start");
    assert!(b.list().unwrap().iter().any(|t| t.id == id && t.live));

    let a = b.attach(&id, Size { cols: 80, rows: 24 }).expect("attach");
    read_until(&a, "hello-t1");
    a.input(b"abc\r".to_vec());
    read_until(&a, "got:abc");

    let ev = wait_event(&events, |e| matches!(e, BackendEvent::Finished { .. }));
    assert_eq!(ev, BackendEvent::Finished { id: id.clone(), exit_code: Some(4), reason: "exited".into() });

    b.end(&id).expect("end");
    assert!(!b.list().unwrap().iter().any(|t| t.id == id));
    hc(&["server", "stop"]);
}

/// What a desk terminal (D19) relies on: a command run by the login shell
/// reports its own exit code and stays listed once it ended. It can't be
/// opened any more, so the app keeps commands attached while they run.
#[test]
#[ignore = "needs herdr-core"]
fn a_finished_command_keeps_its_exit_code_and_screen() {
    let b = HcBackend::connect(SESSION, labels()).expect("connect");
    let events = b.events();
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into());
    let id = b
        .start(StartSpec {
            cwd: std::env::temp_dir(),
            argv: vec![shell, "-lc".into(), "echo app-crashed; exit 3".into()],
            env: BTreeMap::new(),
            labels: labels(),
            size: Size { cols: 80, rows: 24 },
        })
        .expect("start");
    let ev = wait_event(&events, |e| matches!(e, BackendEvent::Finished { .. }));
    assert!(matches!(ev, BackendEvent::Finished { exit_code: Some(3), .. }), "{ev:?}");
    let t = b.list().unwrap().into_iter().find(|t| t.id == id).expect("still listed");
    assert!(!t.live);
    assert_eq!(t.exit_code, Some(3));
    let late = b.attach(&id, Size { cols: 80, rows: 24 });
    assert!(matches!(late, Err(codes_hq_backend::Error::Rpc { ref kind, .. }) if kind == "finished"));
    b.end(&id).expect("end");
    hc(&["server", "stop"]);
}

#[test]
#[ignore = "needs herdr-core"]
fn closing_the_viewer_keeps_the_program() {
    let b = HcBackend::connect(SESSION, labels()).expect("connect");
    let spec = StartSpec {
        cwd: std::env::temp_dir(),
        argv: vec!["sh".into(), "-c".into(), "echo first; read x; echo second:$x; sleep 30".into()],
        env: BTreeMap::new(),
        labels: labels(),
        size: Size { cols: 80, rows: 24 },
    };
    let id = b.start(spec).unwrap();
    let a = b.attach(&id, Size { cols: 80, rows: 24 }).unwrap();
    read_until(&a, "first");
    drop(a);
    // The app closing is the backend going away entirely.
    drop(b);

    let b = HcBackend::connect(SESSION, labels()).expect("reconnect");
    assert!(b.list().unwrap().iter().any(|t| t.id == id && t.live), "program survived");
    let a = b.attach(&id, Size { cols: 80, rows: 24 }).unwrap();
    // The first paint shows the old screen.
    read_until(&a, "first");
    a.input(b"x\r".to_vec());
    read_until(&a, "second:x");
    drop(a);
    b.end(&id).unwrap();
    hc(&["server", "stop"]);
}

#[test]
#[ignore = "needs herdr-core"]
fn reconnects_after_the_core_restarts() {
    let b = HcBackend::connect(SESSION, labels()).expect("connect");
    let events = b.events();
    hc(&["server", "stop"]);
    wait_event(&events, |e| *e == BackendEvent::Disconnected);
    // The supervisor starts the core again by itself.
    wait_event(&events, |e| matches!(e, BackendEvent::Resync { .. }));
    assert!(b.list().is_ok());
    hc(&["server", "stop"]);
}
