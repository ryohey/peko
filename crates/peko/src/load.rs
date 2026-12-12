use crate::task::Job;
use crate::{Image, Lane, Priority, Step, Task};
use serde::Serialize;
use std::hash::Hash;
use std::path::Path;
use std::sync::Arc;
use std::time::UNIX_EPOCH;

/// A value that names one image. Its type picks the loader; its value is
/// the cache key. `KIND` names its entries on disk: keep it when the type
/// is renamed, change it (e.g. `"room/2"`) to make every image of the kind
/// again. Serialization must be deterministic (no hash maps).
pub trait Request: Clone + Eq + Hash + Serialize + Send + Sync + 'static {
    const KIND: &'static str;
}

/// How images of request type `R` are made.
pub trait Load<R: Request>: Send + Sync + 'static {
    /// What the request's sources are now (their files' sizes and times, a
    /// recipe's version). It is part of the disk key; an unknown revision
    /// keeps the image in memory only. Runs on the request's lane.
    fn revision(&self, request: &R) -> Revision {
        let _ = request;
        Revision::unknown()
    }

    /// The lane the request is loaded on.
    fn lane(&self, request: &R) -> Lane {
        let _ = request;
        Lane::IO
    }

    /// What is kept on disk for the request.
    fn disk_policy(&self, request: &R) -> DiskPolicy {
        let _ = request;
        DiskPolicy::Processed
    }

    fn load(&self, request: &R, cx: &LoadContext) -> Result<Loaded, BoxError>;
}

/// The error a loader or codec gives: any error that can cross threads.
pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// What a load gives.
#[non_exhaustive]
pub enum Loaded {
    Image(Image),
    /// Encoded bytes, decoded by the pipeline's decoders.
    Bytes(Vec<u8>),
    /// Other requests to try in order; the first image wins.
    Alternatives(Vec<Alternative>),
}

/// What a load knows of the image wanted.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct LoadContext {
    /// The size the first step makes, if any: a source can decode a
    /// small mip or render at about this size.
    pub target: Option<(u32, u32)>,
    /// The load this is, asked whether anyone still waits.
    pub(crate) job: Option<Arc<Job>>,
}

impl LoadContext {
    /// Whether every task waiting on this load has been dropped. A loader
    /// that takes a while (a download, a render) can check between steps
    /// and return any error: the error of a cancelled load is not kept as
    /// a failure. Never true for a prefetch or a detached task.
    pub fn is_cancelled(&self) -> bool {
        self.job.as_ref().is_some_and(|job| !job.wanted())
    }
}

/// What is kept on disk for a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DiskPolicy {
    /// The processed image, encoded by the pipeline's encoder.
    Processed,
    /// The bytes loaded, processed again on each read (for sources that are
    /// dear to fetch and cheap to decode, such as URLs).
    Original,
    /// Nothing: the image is kept in memory only.
    Skip,
}

/// The revision of a request's sources: part of its disk key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Revision(Option<String>);

impl Revision {
    /// Not known: the image is kept in memory only.
    pub fn unknown() -> Self {
        Self(None)
    }

    /// The request's value says it all (an immutable URL, bytes by id).
    pub fn fixed() -> Self {
        Self(Some(String::new()))
    }

    /// A version, such as a recipe's.
    pub fn version(version: impl std::fmt::Display) -> Self {
        Self(Some(version.to_string()))
    }

    /// The file at `path` by size and modification time; unknown without
    /// them.
    pub fn file(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref();
        let revision = std::fs::metadata(path).ok().and_then(|meta| {
            let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
            Some(format!(
                "{} {} {}",
                path.display(),
                meta.len(),
                modified.as_nanos()
            ))
        });
        Self(revision)
    }

    /// Both revisions; unknown if either is.
    pub fn and(self, other: Revision) -> Self {
        match (self.0, other.0) {
            (Some(a), Some(b)) if a.is_empty() => Self(Some(b)),
            (Some(a), Some(b)) if b.is_empty() => Self(Some(a)),
            (Some(a), Some(b)) => Self(Some(format!("{a}\n{b}"))),
            _ => Self(None),
        }
    }

    pub fn is_known(&self) -> bool {
        self.0.is_some()
    }

    pub(crate) fn as_str(&self) -> Option<&str> {
        self.0.as_deref()
    }
}

/// Another request a load falls back on, made by
/// [`crate::Images::alternative`].
pub struct Alternative(pub(crate) Box<dyn FnOnce(&[Step], Priority) -> Task + Send>);

impl std::fmt::Debug for Loaded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Loaded::Image(image) => f.debug_tuple("Image").field(image).finish(),
            Loaded::Bytes(bytes) => write!(f, "Bytes({} bytes)", bytes.len()),
            Loaded::Alternatives(list) => write!(f, "Alternatives({})", list.len()),
        }
    }
}

impl std::fmt::Debug for Alternative {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Alternative")
    }
}
