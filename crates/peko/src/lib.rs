//! Image loading with typed requests and memory and disk caches, modeled on
//! Kingfisher, SDWebImage, and Nuke.
//!
//! * A request is a value of its own type ([`Request`]) that names one image.
//! * A loader is bound to a request type ([`Load`]); registering it on a
//!   [`Pipeline`] gives the typed handle [`Images`], the only way to ask for
//!   that kind.
//! * Processing steps are values ([`Step`], [`Resize`]) and part of the
//!   cache key.
//! * The pipeline looks in memory, then (on a lane thread) on disk, then
//!   loads, processes and stores; one load per key at a time.
//! * Storage is swappable: [`MemoryStorage`] holds decoded images,
//!   [`DiskStorage`] holds bytes per key, an [`Encoder`] picks their format.

mod codec;
mod error;
mod image;
mod key;
mod lane;
mod load;
mod pipeline;
mod process;
mod run;
mod standard;
mod storage;
mod task;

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
pub use load::{Alternative, BoxError, DiskPolicy, Load, LoadContext, Loaded, Request, Revision};
pub use pipeline::{Ask, Images, Pipeline, PipelineBuilder};
pub use process::{Custom, Fit, Process, Resize, Step};
#[cfg(feature = "http")]
pub use standard::UrlLoader;
pub use standard::{Bytes, BytesLoader, FileLoader, FilePath, IntoRequest, Url};
#[cfg(not(target_family = "wasm"))]
pub use storage::MokaMemory;
pub use storage::{DiskStorage, FileDisk, LruMemory, MemoryStorage};
pub use task::{Task, TaskFuture};

#[cfg(test)]
mod tests;
