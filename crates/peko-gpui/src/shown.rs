//! The images gpui draws, least recently drawn out past a byte limit.

use gpui::RenderImage;
use peko::CacheKey;
use std::collections::HashMap;
use std::sync::Arc;

pub(crate) struct Shown {
    images: HashMap<CacheKey, (Arc<RenderImage>, u64)>,
    bytes: u64,
    limit: u64,
    clock: u64,
}

fn size(image: &RenderImage) -> u64 {
    image.as_bytes(0).map_or(0, |bytes| bytes.len() as u64)
}

impl Shown {
    pub(crate) fn new(limit: u64) -> Self {
        Self {
            images: HashMap::new(),
            bytes: 0,
            limit,
            clock: 0,
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.images.len()
    }

    /// The image drawn for `key`, marked as drawn now.
    pub(crate) fn get(&mut self, key: &CacheKey) -> Option<Arc<RenderImage>> {
        self.clock += 1;
        let (image, drawn) = self.images.get_mut(key)?;
        *drawn = self.clock;
        Some(image.clone())
    }

    /// Keep `image` for `key`; the images that no longer fit.
    pub(crate) fn insert(
        &mut self,
        key: CacheKey,
        image: Arc<RenderImage>,
    ) -> Vec<Arc<RenderImage>> {
        self.clock += 1;
        self.bytes += size(&image);
        let mut evicted = Vec::new();
        if let Some((old, _)) = self.images.insert(key.clone(), (image, self.clock)) {
            self.bytes -= size(&old);
            evicted.push(old);
        }
        while self.bytes > self.limit && self.images.len() > 1 {
            let oldest = self
                .images
                .iter()
                .filter(|(k, _)| **k != key)
                .min_by_key(|(_, (_, drawn))| *drawn)
                .map(|(k, _)| k.clone());
            let Some((image, _)) = oldest.and_then(|k| self.images.remove(&k)) else {
                break;
            };
            self.bytes -= size(&image);
            evicted.push(image);
        }
        evicted
    }
}
