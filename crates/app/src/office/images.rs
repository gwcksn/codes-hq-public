//! Tinted images, loaded in the background the first time they're asked
//! for. Until then `get` returns `None` and the room is drawn without them.
//!
//! One cache for the whole app (the office and the faces in the panels
//! share it). A picture that hasn't been drawn for a while is let go, in
//! memory and on the GPU, so the cache holds what's on screen rather than
//! everything ever shown. Pictures are decoded on one thread of their own:
//! each thread that allocates gets its own malloc arena, and with the
//! executor's many workers the freed decoding space was never given back.

use crate::assets::{self, ImageKey, Loaded};
use futures::channel::oneshot;
use gpui::{App, EntityId, Global};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// A picture not drawn for this long is a candidate to let go.
const UNUSED: Duration = Duration::from_secs(180);
/// How often the cache looks for such pictures.
const SWEEP: Duration = Duration::from_secs(30);

struct Entry {
    /// `None` while loading, or for good if it failed (the room goes without).
    slot: Option<Arc<Loaded>>,
    loading: bool,
    used: Instant,
}

#[derive(Default)]
pub struct Images {
    map: HashMap<ImageKey, Entry>,
    /// Who has asked, to redraw when a picture arrives or before one goes.
    users: HashSet<EntityId>,
    /// The last time anything was drawn from the cache.
    last_use: Option<Instant>,
    /// When the sweep last found unused pictures and asked everyone to redraw.
    marked: Option<Instant>,
    sweeping: bool,
}

impl Global for Images {}

/// The picture for `key`, if it's loaded; starts loading it if not. `who`
/// is redrawn when it arrives (a view, or a model its views observe).
pub fn get(key: ImageKey, who: EntityId, cx: &mut App) -> Option<Arc<Loaded>> {
    let now = Instant::now();
    let images = cx.default_global::<Images>();
    images.users.insert(who);
    images.last_use = Some(now);
    if let Some(e) = images.map.get_mut(&key) {
        e.used = now;
        return e.slot.clone();
    }
    images.map.insert(key.clone(), Entry { slot: None, loading: true, used: now });
    let start_sweep = !std::mem::replace(&mut images.sweeping, true);
    let done = decode(key.clone());
    cx.spawn(async move |cx| {
        let loaded = done.await.unwrap_or_else(|_| Err("the image thread stopped".into()));
        cx.update(|cx| {
            let images = cx.global_mut::<Images>();
            let Some(e) = images.map.get_mut(&key) else { return };
            e.loading = false;
            e.used = Instant::now();
            match loaded {
                Ok(l) => e.slot = Some(Arc::new(l)),
                Err(err) => log::warn!("image {key:?}: {err}"),
            }
            let users: Vec<EntityId> = images.users.iter().copied().collect();
            for id in users {
                cx.notify(id);
            }
        })
    })
    .detach();
    if start_sweep {
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(SWEEP).await;
                cx.update(sweep);
            }
        })
        .detach();
    }
    None
}

/// Lets go of pictures nobody has drawn for `UNUSED`, in two steps. First
/// everyone is asked to redraw, because a cached view can keep showing a
/// picture without asking for it again. One sweep later, what still wasn't
/// asked for goes. While nothing draws at all (the window is hidden) it
/// waits, so coming back never finds an empty room.
fn sweep(cx: &mut App) {
    let now = Instant::now();
    let images = cx.global_mut::<Images>();
    let mut dropped = Vec::new();
    if let Some(marked) = images.marked {
        if images.last_use.is_none_or(|t| t <= marked) {
            return; // nothing drawn since; try again later
        }
        images.map.retain(|_, e| {
            let keep = e.loading || e.slot.is_none() || e.used > marked;
            if !keep && let Some(l) = e.slot.take() {
                dropped.push(l);
            }
            keep
        });
        images.marked = None;
    } else if images.map.values().any(|e| e.slot.is_some() && now.duration_since(e.used) > UNUSED) {
        images.marked = Some(now);
        let users: Vec<EntityId> = images.users.iter().copied().collect();
        for id in users {
            cx.notify(id);
        }
    }
    if !dropped.is_empty() {
        let bytes: usize = dropped.iter().map(|l| (0..l.image.frame_count()).map(|f| l.image.as_bytes(f).map_or(0, |b| b.len())).sum::<usize>()).sum();
        log::info!("images: let go of {} pictures, {} MB", dropped.len(), bytes >> 20);
    }
    for l in dropped {
        // Frees its tiles in every window's texture atlas.
        cx.drop_image(l.image.clone(), None);
    }
}

type Job = (ImageKey, oneshot::Sender<Result<Loaded, String>>);

/// Sends `key` to the image thread, started the first time.
fn decode(key: ImageKey) -> oneshot::Receiver<Result<Loaded, String>> {
    static JOBS: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
    let jobs = JOBS.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("images".into())
            .spawn(move || {
                for (key, reply) in rx {
                    let _ = reply.send(assets::load(&key));
                }
            })
            .expect("start the image thread");
        tx
    });
    let (tx, rx) = oneshot::channel();
    let _ = jobs.send((key, tx));
    rx
}
