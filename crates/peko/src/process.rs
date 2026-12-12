//! Processing steps: values, so they are part of the cache key.

use crate::Image;
use serde::{Serialize, Serializer};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Step: one step of processing an image after it's decoded.
///
/// A request's steps run in order, each on the image the step before made, and they are part
/// of the image's key in memory and on disk.
#[derive(Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Step {
    /// Scale to a size; see [`Resize`].
    Resize(Resize),
    /// A [`Processor`] of your own.
    Custom(Custom),
}

impl Step {
    /// A step that runs `processor`.
    pub fn custom(processor: impl Processor) -> Self {
        Step::Custom(Custom(Arc::new(processor)))
    }

    /// A step that runs `process`, named `id` in cache keys. Give each
    /// processing, and each of its settings, an id of its own, such as
    /// `"grayscale"` or `"blur/4"`.
    pub fn from_fn(
        id: impl Into<String>,
        process: impl Fn(Image) -> Image + Send + Sync + 'static,
    ) -> Self {
        Self::custom(FnProcessor {
            id: id.into(),
            process,
        })
    }

    pub(crate) fn apply(&self, image: Image) -> Image {
        match self {
            Step::Resize(resize) => resize.apply(image),
            Step::Custom(custom) => custom.0.process(image),
        }
    }

    /// The size this step makes of an image of unknown size, if it says.
    pub(crate) fn target(&self) -> Option<(u32, u32)> {
        match self {
            Step::Resize(resize) => Some((resize.width, resize.height)),
            Step::Custom(_) => None,
        }
    }
}

impl fmt::Debug for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Step::Resize(resize) => f.debug_tuple("Resize").field(resize).finish(),
            Step::Custom(custom) => f.debug_tuple("Custom").field(&custom.0.id()).finish(),
        }
    }
}

impl Serialize for Step {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Step::Resize(resize) => {
                serializer.serialize_newtype_variant("Step", 0, "Resize", resize)
            }
            Step::Custom(custom) => {
                serializer.serialize_newtype_variant("Step", 1, "Custom", custom.0.id())
            }
        }
    }
}

/// Processor: processing of your own, such as rounding corners, a blur, or
/// a filter.
///
/// Add one to a request with [`Request::process`](crate::Request::process).
///
/// ```
/// use peko::{Image, Processor};
///
/// /// Gray, by the average of red, green and blue.
/// struct Grayscale;
///
/// impl Processor for Grayscale {
///     fn id(&self) -> &str {
///         "grayscale"
///     }
///
///     fn process(&self, image: Image) -> Image {
///         let (width, height) = (image.width(), image.height());
///         let mut rgba = image.into_rgba();
///         for pixel in rgba.chunks_exact_mut(4) {
///             let gray = ((pixel[0] as u16 + pixel[1] as u16 + pixel[2] as u16) / 3) as u8;
///             pixel[..3].fill(gray);
///         }
///         Image::new(width, height, rgba).expect("same size")
///     }
/// }
/// ```
pub trait Processor: Send + Sync + 'static {
    /// Names this processing and its settings in cache keys. Two steps
    /// with the same id are taken to make the same image, so put each
    /// setting in it, such as `"blur/4"`. Change it when the output
    /// changes, and the images made before are made again.
    fn id(&self) -> &str;

    /// Makes the processed image. It runs on the lane of the source's
    /// loader, never on the caller's thread.
    fn process(&self, image: Image) -> Image;
}

/// A [`Processor`] in a [`Step`], compared and hashed by its id.
#[derive(Clone)]
pub struct Custom(Arc<dyn Processor>);

impl Custom {
    /// The id of the processing.
    pub fn id(&self) -> &str {
        self.0.id()
    }
}

impl fmt::Debug for Custom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Custom").field(&self.0.id()).finish()
    }
}

impl PartialEq for Custom {
    fn eq(&self, other: &Self) -> bool {
        self.0.id() == other.0.id()
    }
}

impl Eq for Custom {}

impl Hash for Custom {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.id().hash(state);
    }
}

struct FnProcessor<F> {
    id: String,
    process: F,
}

impl<F: Fn(Image) -> Image + Send + Sync + 'static> Processor for FnProcessor<F> {
    fn id(&self) -> &str {
        &self.id
    }

    fn process(&self, image: Image) -> Image {
        (self.process)(image)
    }
}

/// Fit: how an image meets the size of a [`Resize`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[non_exhaustive]
pub enum Fit {
    /// Whole, within the size (one side may be shorter).
    Contain,
    /// Covering the size exactly, the overflow cut off evenly.
    Cover,
}

/// Resize: scale to a size in pixels, by averaging the source pixels each target
/// pixel covers (alpha-weighted, so clear pixels do not darken edges).
/// Made by [`Resize::new`], [`Resize::contain`] or [`Resize::cover`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[non_exhaustive]
pub struct Resize {
    pub width: u32,
    pub height: u32,
    pub fit: Fit,
    /// Whether a smaller image grows; by default it keeps its size.
    pub upscale: bool,
}

impl Resize {
    /// To `width` x `height` by `fit`; a smaller image keeps its size.
    pub const fn new(width: u32, height: u32, fit: Fit) -> Self {
        Self {
            width,
            height,
            fit,
            upscale: false,
        }
    }

    /// Whole, within `width` x `height`.
    pub const fn contain(width: u32, height: u32) -> Self {
        Self::new(width, height, Fit::Contain)
    }

    /// Covering `width` x `height`, the overflow cut off evenly.
    pub const fn cover(width: u32, height: u32) -> Self {
        Self::new(width, height, Fit::Cover)
    }

    /// Whether a smaller image grows to the size.
    #[must_use]
    pub const fn upscale(mut self, upscale: bool) -> Self {
        self.upscale = upscale;
        self
    }

    fn apply(&self, image: Image) -> Image {
        let (w, h) = (image.width() as f64, image.height() as f64);
        if w == 0.0 || h == 0.0 || self.width == 0 || self.height == 0 {
            return image;
        }
        let (sx, sy) = (self.width as f64 / w, self.height as f64 / h);
        let mut scale = match self.fit {
            Fit::Contain => sx.min(sy),
            Fit::Cover => sx.max(sy),
        };
        if !self.upscale {
            scale = scale.min(1.0);
        }
        let side = |length: f64, limit: u32| ((length * scale).round() as u32).clamp(1, limit);
        let (out_w, out_h) = match self.fit {
            Fit::Contain => (side(w, u32::MAX), side(h, u32::MAX)),
            Fit::Cover => (side(w, self.width), side(h, self.height)),
        };
        // The source rectangle the output shows: all of it, or its middle.
        let (cw, ch) = (out_w as f64 / scale, out_h as f64 / scale);
        let rect = [(w - cw) / 2.0, (h - ch) / 2.0, cw, ch];
        if out_w == image.width() && out_h == image.height() && rect[0] == 0.0 && rect[1] == 0.0 {
            return image;
        }
        resample(&image, rect, out_w, out_h)
    }
}

/// Average the rectangle `rect` (x, y, width, height in source pixels) of
/// `image` into `out_w` x `out_h` pixels, rows then columns.
fn resample(image: &Image, rect: [f64; 4], out_w: u32, out_h: u32) -> Image {
    let (w, h) = (image.width() as usize, image.height() as usize);
    let premultiplied: Vec<[f32; 4]> = image
        .rgba()
        .chunks_exact(4)
        .map(|p| {
            let a = p[3] as f32 / 255.0;
            [
                p[0] as f32 * a,
                p[1] as f32 * a,
                p[2] as f32 * a,
                p[3] as f32,
            ]
        })
        .collect();
    let columns = coverage(rect[0], rect[2], out_w as usize, w);
    let rows = coverage(rect[1], rect[3], out_h as usize, h);
    // Horizontal pass: every source row into out_w pixels.
    let mut across = vec![[0.0f32; 4]; out_w as usize * h];
    for y in 0..h {
        let row = &premultiplied[y * w..(y + 1) * w];
        for (x, weights) in columns.iter().enumerate() {
            across[y * out_w as usize + x] = blend(weights.iter().map(|&(i, k)| (row[i], k)));
        }
    }
    let mut rgba = Vec::with_capacity(out_w as usize * out_h as usize * 4);
    for weights in &rows {
        for x in 0..out_w as usize {
            let p = blend(
                weights
                    .iter()
                    .map(|&(i, k)| (across[i * out_w as usize + x], k)),
            );
            let alpha = p[3];
            let unpremultiply = |c: f32| {
                if alpha > 0.0 {
                    (c / (alpha / 255.0)).round().clamp(0.0, 255.0) as u8
                } else {
                    0
                }
            };
            rgba.extend([
                unpremultiply(p[0]),
                unpremultiply(p[1]),
                unpremultiply(p[2]),
                alpha.round().clamp(0.0, 255.0) as u8,
            ]);
        }
    }
    Image::new(out_w, out_h, rgba).expect("resampled pixels fill the image")
}

/// For each of `count` outputs spanning `[start, start + length)` of a
/// `size`-pixel axis: the source pixels it covers and by how much.
fn coverage(start: f64, length: f64, count: usize, size: usize) -> Vec<Vec<(usize, f32)>> {
    let step = length / count as f64;
    (0..count)
        .map(|o| {
            let a = start + o as f64 * step;
            let b = a + step;
            let first = (a.floor().max(0.0) as usize).min(size - 1);
            let last = ((b.ceil() as usize).max(first + 1)).min(size);
            let weights: Vec<(usize, f32)> = (first..last)
                .map(|i| {
                    let overlap = (b.min(i as f64 + 1.0) - a.max(i as f64)).max(0.0);
                    (i, overlap as f32)
                })
                .filter(|&(_, k)| k > 0.0)
                .collect();
            if weights.is_empty() {
                vec![(first, 1.0)]
            } else {
                weights
            }
        })
        .collect()
}

fn blend(samples: impl Iterator<Item = ([f32; 4], f32)>) -> [f32; 4] {
    let mut sum = [0.0f32; 4];
    let mut total = 0.0;
    for (p, k) in samples {
        for (s, c) in sum.iter_mut().zip(p) {
            *s += c * k;
        }
        total += k;
    }
    sum.map(|s| if total > 0.0 { s / total } else { 0.0 })
}

/// Run `steps` in order.
pub(crate) fn apply(steps: &[Step], image: Image) -> Image {
    steps.iter().fold(image, |image, step| step.apply(image))
}
