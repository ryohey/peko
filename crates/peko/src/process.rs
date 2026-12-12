//! Processing steps: values, so they are part of the cache key.

use crate::Image;
use serde::Serialize;

/// One step of processing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[non_exhaustive]
pub enum Step {
    Resize(Resize),
}

impl Step {
    pub(crate) fn apply(&self, image: Image) -> Image {
        match self {
            Step::Resize(resize) => resize.apply(image),
        }
    }

    /// The size this step makes of an image of unknown size, if it says.
    pub(crate) fn target(&self) -> Option<(u32, u32)> {
        match self {
            Step::Resize(resize) => Some((resize.width, resize.height)),
        }
    }
}

/// How an image meets the size of a [`Resize`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[non_exhaustive]
pub enum Fit {
    /// Whole, within the size (one side may be shorter).
    Contain,
    /// Covering the size exactly, the overflow cut off evenly.
    Cover,
}

/// Scale to a size in pixels, by averaging the source pixels each target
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
