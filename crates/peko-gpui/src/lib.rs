//! peko's images in GPUI. [`img`] takes a source (a type of your own, a
//! URL string or a path) and returns gpui's own `Img`, so sizing, fit, loading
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
//!
//! A load belongs to the elements that draw its image. An element not drawn
//! in a frame (scrolled out of a list, its view closed or showing another
//! image) lets go of the load, and a load no element and no other task
//! waits for is cancelled. To keep loading what is off screen, prefetch it
//! with [`peko::Request::prefetch`].

use gpui::{
    App, ElementId, EntityId, Global, ImageCacheError, ImageSource, Img, RenderImage, Window,
};
use peko::{Image, IntoSource, Pipeline, Request, Task};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

mod shown;
use shown::Shown;

/// The pipeline `img` asks and the images drawn.
struct Peko {
    pipeline: Pipeline,
    shown: Shown,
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
    });
}

/// The pipeline given to [`init`], to register loaders or prefetch from
/// anywhere with the app; None before `init`.
pub fn pipeline(cx: &App) -> Option<Pipeline> {
    cx.try_global::<Peko>().map(|peko| peko.pipeline.clone())
}

/// The image `source` names, as gpui's `Img`.
pub fn img(source: impl IntoSource) -> Img {
    img_with(source, |request| request)
}

/// [`img`] with the request's processing and priority chosen, e.g.
/// `img_with(room, |request| request.resize(Resize::cover(192, 128)))`.
pub fn img_with<I: IntoSource>(
    source: I,
    configure: impl Fn(Request<I::Source>) -> Request<I::Source> + 'static,
) -> Img {
    let source = source.into_source();
    gpui::img(ImageSource::Custom(Arc::new(move |window, cx| {
        let Some(peko) = cx.try_global::<Peko>() else {
            return Some(Err(error("peko_gpui::init was not called")));
        };
        let request = configure(peko.pipeline.request(source.clone()));
        show(request, window, cx)
    })))
}

/// The drawn image of `request`, or None while it loads.
fn show<S: peko::Source>(
    request: Request<S>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
    let key = request.key();
    if let Some(image) = cx.global_mut::<Peko>().shown.get(&key) {
        return Some(Ok(image));
    }
    match request.cached() {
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
    // The element's state holds its task: gpui drops the state of an
    // element not drawn in a frame, and with it the task.
    let view = window.current_view();
    let mut hasher = std::hash::DefaultHasher::new();
    key.hash(&mut hasher);
    let id = ElementId::NamedInteger("peko".into(), hasher.finish());
    window.with_global_id(id, |id, window| {
        window.with_element_state(id, |loading: Option<Loading>, _| {
            (
                (),
                loading.unwrap_or_else(|| Loading::start(request, view, cx)),
            )
        });
    });
    None
}

/// A load an element waits for.
struct Loading {
    _task: Task,
}

impl Loading {
    /// Start `request` and redraw `view` when it is done; a cancelled load
    /// redraws nothing.
    fn start<S: peko::Source>(request: Request<S>, view: EntityId, cx: &mut App) -> Self {
        let task = request.start();
        let (done, finished) = futures_channel::oneshot::channel();
        task.on_done(move |_| {
            done.send(()).ok();
        });
        cx.spawn(async move |cx| {
            if finished.await.is_ok() {
                cx.update(|cx| cx.notify(view));
            }
        })
        .detach();
        Self { _task: task }
    }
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
