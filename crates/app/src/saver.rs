//! Saves `office.json` on its own thread, in order, so a slow disk never
//! freezes the window.

use codes_hq_model::Office;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// How long quitting waits for the last save.
const QUIT_WAIT: Duration = Duration::from_secs(3);

enum Msg {
    Save(Box<Office>),
    /// Answered once everything sent before it is on disk.
    Flush(Sender<()>),
}

#[derive(Clone)]
pub struct Saver(Sender<Msg>);

impl Saver {
    /// `failed` gets the reason when a save doesn't work.
    pub fn start(path: PathBuf, failed: impl Fn(String) + Send + 'static) -> Self {
        let (tx, rx) = channel();
        std::thread::Builder::new().name("office-saver".into()).spawn(move || run(rx, path, failed)).expect("spawn the saver");
        Self(tx)
    }

    pub fn save(&self, office: &Office) {
        let _ = self.0.send(Msg::Save(Box::new(office.clone())));
    }

    /// Waits until everything is saved. Blocks: only for quitting.
    pub fn flush(&self) {
        let (tx, rx) = channel();
        if self.0.send(Msg::Flush(tx)).is_ok() && rx.recv_timeout(QUIT_WAIT).is_err() {
            log::error!("the last save of the office didn't finish");
        }
    }
}

fn run(rx: Receiver<Msg>, path: PathBuf, failed: impl Fn(String)) {
    while let Ok(first) = rx.recv() {
        // Only the newest of the waiting saves has to be written.
        let (mut newest, mut waiting) = (None, vec![]);
        for msg in std::iter::once(first).chain(rx.try_iter()) {
            match msg {
                Msg::Save(o) => newest = Some(o),
                Msg::Flush(tx) => waiting.push(tx),
            }
        }
        if let Some(Err(e)) = newest.map(|o| o.save(&path)) {
            log::error!("saving office: {e}");
            failed(e.to_string());
        }
        for tx in waiting {
            let _ = tx.send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_save_is_on_disk_after_a_flush_and_a_failure_is_told() {
        let dir = std::env::temp_dir().join(format!("codes-hq-saver-{}", std::process::id()));
        let file = dir.join("office.json");
        let (tx, errors) = channel();
        let tell = move |e| tx.send(e).unwrap();
        let saver = Saver::start(file.clone(), tell.clone());
        let mut office = Office::default();
        for i in 0..20 {
            office.add_desk(format!("/p/{i}").into());
            saver.save(&office);
        }
        saver.flush();
        assert_eq!(Office::load(&file).unwrap().desks.len(), 20);
        assert!(errors.try_recv().is_err());
        // A file where the folder should be.
        let saver = Saver::start(file.join("office.json"), tell);
        saver.save(&office);
        saver.flush();
        assert!(errors.try_recv().is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }
}
