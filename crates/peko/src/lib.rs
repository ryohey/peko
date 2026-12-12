//! Images for GPUI apps and other Rust programs: loaded by URL, path, or a
//! type of your own, processed, and kept in memory and on disk.
//!
//! A [`Source`] names an image. A [`Request`] asks the [`Pipeline`] for it,
//! with the [`Step`]s that process it and a [`Priority`]. Started, a request
//! is a [`Task`], which ends in an [`Outcome`]: the [`Image`] or an
//! [`Error`]. The images of each source type are made by its [`Loader`];
//! [`Decoder`]s turn the bytes it gives into pixels. Results are kept in a
//! [`MemoryCache`] and, if you add one, a [`DiskCache`], under a
//! [`CacheKey`]. Loads run on [`Lane`]s, never on the caller's thread, and
//! stop when every task waiting on them is dropped.
//!
//! ```no_run
//! use peko::{Pipeline, Resize};
//!
//! let pipeline = Pipeline::new();
//! let image = pipeline
//!     .request("photos/cat.png")
//!     .resize(Resize::cover(320, 240))
//!     .wait()?;
//! println!("{}x{}", image.width(), image.height());
//! # Ok::<(), std::sync::Arc<peko::Error>>(())
//! ```
//!
//! The guide at <https://ryohey.github.io/peko/> covers each part in turn.

mod cache;
mod codec;
mod error;
mod image;
mod key;
mod lane;
mod pipeline;
mod process;
mod run;
mod source;
mod standard;
mod task;

#[cfg(not(target_family = "wasm"))]
pub use cache::MokaCache;
pub use cache::{DiskCache, FileCache, LruCache, MemoryCache};
#[cfg(feature = "bmp")]
pub use codec::Bmp;
#[cfg(feature = "gif")]
pub use codec::Gif;
#[cfg(feature = "ico")]
pub use codec::Ico;
#[cfg(feature = "jpeg")]
pub use codec::Jpeg;
#[cfg(feature = "png")]
pub use codec::Png;
#[cfg(feature = "webp")]
pub use codec::WebP;
pub use codec::{Decoder, Encoder, Raw};
pub use error::{Error, Outcome};
pub use image::Image;
pub use key::{CacheKey, DiskKey};
pub use lane::{Lane, Priority};
pub use pipeline::{Images, Pipeline, PipelineBuilder, Request};
pub use process::{Custom, Fit, Processor, Resize, Step};
pub use source::{
    Alternative, BoxError, DiskPolicy, LoadContext, Loaded, Loader, Revision, Source,
};
#[cfg(feature = "http")]
pub use standard::UrlLoader;
pub use standard::{Bytes, BytesLoader, FileLoader, FilePath, IntoSource, Url};
pub use task::{Task, TaskFuture};

#[cfg(test)]
mod tests;
