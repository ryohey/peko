//! peko's images in gpui. [`img`] takes a request (a typed one, a URL
//! string or a path) and returns gpui's own `Img`, so sizing, fit, loading
//! and fallback views are written as with `gpui::img`:
//!
//! ```ignore
//! use gpui::*;
//! use peko_gpui::img; // replaces gpui's img for this module
//!
//! peko_gpui::init(cx, pipeline);
//! img(RoomThumbnail { room }).id(("room", i)).size(px(64.)).object_fit(ObjectFit::Cover)
//! ```
//!
//! Give each image an `.id(..)`, unique among its siblings: gpui keeps an
//! image's loading state (its `with_loading` view, a redraw when the load
//! ends) only for an element with an id.
//!
//! A frame asks memory only; a miss starts the load and the view that drew
//! the image is notified when it is in. The images gpui draws are kept per
//! key up to a byte limit and released from the GPU when evicted.

use gpui::{App, EntityId, Global, ImageCacheError, ImageSource, Img, RenderImage, Window};
use peko::{Ask, CacheKey, Image, IntoRequest, Pipeline};
use std::collections::HashMap;
use std::sync::Arc;

mod shown;
use shown::Shown;

/// The pipeline `img` asks, the images drawn and the views waiting.
struct Peko {
    pipeline: Pipeline,
    shown: Shown,
    waiting: HashMap<CacheKey, Vec<EntityId>>,
}

impl Global for Peko {}

/// How the images gpui draws are kept.
#[derive(Debug, Clone)]
#[must_use]
pub struct Config {
    drawn_image_limit: u64,
}

impl Default for Config {
    /// Up to 128 MiB of drawn images.
    fn default() -> Self {
        Self {
            drawn_image_limit: 128 << 20,
        }
    }
}

impl Config {
    pub fn new() -> Self {
        Self::default()
    }

    /// Keep up to `bytes` of drawn images; past it the least recently
    /// drawn are released from the GPU.
    pub fn drawn_image_limit(mut self, bytes: u64) -> Self {
        self.drawn_image_limit = bytes;
        self
    }
}

/// Make `pipeline` the one `img` asks, with [`Config`]'s defaults.
pub fn init(cx: &mut App, pipeline: Pipeline) {
    init_with_config(cx, pipeline, Config::default());
}

/// [`init`] with `config`, e.g.
/// `init_with_config(cx, pipeline, Config::new().drawn_image_limit(64 << 20))`.
pub fn init_with_config(cx: &mut App, pipeline: Pipeline, config: Config) {
    cx.set_global(Peko {
        pipeline,
        shown: Shown::new(config.drawn_image_limit),
        waiting: HashMap::new(),
    });
}

/// The pipeline given to [`init`], to register loaders or prefetch from
/// anywhere with the app; None before `init`.
pub fn pipeline(cx: &App) -> Option<Pipeline> {
    cx.try_global::<Peko>().map(|peko| peko.pipeline.clone())
}

/// The image of `request` as gpui's `Img`.
pub fn img(request: impl IntoRequest) -> Img {
    img_with(request, |ask| ask)
}

/// [`img`] with the request's processing and priority chosen, e.g.
/// `img_with(room, |ask| ask.resize(Resize::cover(192, 128)))`.
pub fn img_with<I: IntoRequest>(
    request: I,
    configure: impl Fn(Ask<I::Request>) -> Ask<I::Request> + 'static,
) -> Img {
    let request = request.into_request();
    gpui::img(ImageSource::Custom(Arc::new(move |window, cx| {
        let Some(peko) = cx.try_global::<Peko>() else {
            return Some(Err(error("peko_gpui::init was not called")));
        };
        let ask = configure(peko.pipeline.request(request.clone()));
        show(ask, window, cx)
    })))
}

/// The drawn image of `ask`, or None while it loads.
fn show<R: peko::Request>(
    ask: Ask<R>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
    let key = ask.key();
    if let Some(image) = cx.global_mut::<Peko>().shown.get(&key) {
        return Some(Ok(image));
    }
    match ask.cached() {
        Some(Ok(image)) => {
            let image = render_image(&image);
            let evicted = cx.global_mut::<Peko>().shown.insert(key, image.clone());
            for old in evicted {
                cx.drop_image(old, Some(window));
            }
            return Some(Ok(image));
        }
        Some(Err(failure)) => return Some(Err(error(failure))),
        None => {}
    }
    let view = window.current_view();
    let waiting = cx
        .global_mut::<Peko>()
        .waiting
        .entry(key.clone())
        .or_default();
    let first = waiting.is_empty();
    if !waiting.contains(&view) {
        waiting.push(view);
    }
    if first {
        let task = ask.start();
        cx.spawn(async move |cx| {
            task.await.ok();
            cx.update(|cx| {
                let views = cx.global_mut::<Peko>().waiting.remove(&key);
                for view in views.into_iter().flatten() {
                    cx.notify(view);
                }
            });
        })
        .detach();
    }
    None
}

fn error(message: impl std::fmt::Display) -> ImageCacheError {
    ImageCacheError::Other(Arc::new(anyhow::anyhow!("{message}")))
}

/// The BGRA frame gpui draws.
fn render_image(image: &Image) -> Arc<RenderImage> {
    let mut bgra = image.rgba().to_vec();
    for pixel in bgra.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let frame = image::RgbaImage::from_raw(image.width(), image.height(), bgra)
        .expect("an image's pixels fill it");
    Arc::new(RenderImage::new(vec![image::Frame::new(frame)]))
}

#[cfg(test)]
mod tests;
