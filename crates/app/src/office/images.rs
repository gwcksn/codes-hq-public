//! Tinted images, loaded on a background thread the first time they're
//! asked for. Until then `get` returns `None` and the room is drawn
//! without them.

use crate::assets::{self, ImageKey, Loaded};
use gpui::Context;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub struct Images {
    map: HashMap<ImageKey, Option<Arc<Loaded>>>,
}

impl Images {
    /// `field` finds this cache inside the view, so the background task
    /// can put the result back.
    pub fn get<V: 'static>(
        &mut self,
        key: ImageKey,
        cx: &mut Context<V>,
        field: fn(&mut V) -> &mut Images,
    ) -> Option<Arc<Loaded>> {
        if let Some(slot) = self.map.get(&key) {
            return slot.clone();
        }
        self.map.insert(key.clone(), None);
        cx.spawn(async move |this, cx| {
            let k = key.clone();
            let loaded = cx.background_executor().spawn(async move { assets::load(&k) }).await;
            let _ = this.update(cx, |view, cx| match loaded {
                Ok(l) => {
                    field(view).map.insert(key, Some(Arc::new(l)));
                    cx.notify();
                }
                // Stays None: the room just goes without that picture.
                Err(e) => log::warn!("image {key:?}: {e}"),
            });
        })
        .detach();
        None
    }
}
