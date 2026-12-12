use crate::{Revision, Source, Step};
use std::any::Any;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// A source of any type, compared and hashed as its own type.
trait AnySource: Any + Send + Sync {
    fn same(&self, other: &dyn AnySource) -> bool;
    fn hash_into(&self, state: &mut dyn Hasher);
    fn json(&self) -> String;
    fn as_any(&self) -> &dyn Any;
}

impl<S: Source> AnySource for S {
    fn same(&self, other: &dyn AnySource) -> bool {
        other.as_any().downcast_ref::<S>() == Some(self)
    }

    fn hash_into(&self, mut state: &mut dyn Hasher) {
        self.hash(&mut state);
    }

    fn json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// CacheKey: a source and the steps that process its image.
///
/// The key in memory and of loads in flight. Two requests with equal keys
/// share one load and one image.
#[derive(Clone)]
pub struct CacheKey {
    kind: &'static str,
    source: Arc<dyn AnySource>,
    steps: Arc<[Step]>,
}

impl CacheKey {
    pub(crate) fn new<S: Source>(source: S, steps: Arc<[Step]>) -> Self {
        Self {
            kind: S::KIND,
            source: Arc::new(source),
            steps,
        }
    }

    /// The [`crate::Source::KIND`] of the source.
    pub fn source_kind(&self) -> &'static str {
        self.kind
    }

    /// The source, if it is an `S`.
    pub fn source<S: Source>(&self) -> Option<&S> {
        self.source.as_any().downcast_ref()
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// The key on disk, with the source's revision; None when it is unknown.
    pub(crate) fn disk(&self, revision: &Revision, processed: bool) -> Option<DiskKey> {
        let revision = revision.as_str()?;
        let steps = if processed {
            serde_json::to_string(&*self.steps).unwrap_or_default()
        } else {
            "original".into()
        };
        Some(DiskKey(format!(
            "{}\n{}\n{revision}\n{steps}",
            self.kind,
            self.source.json()
        )))
    }
}

impl PartialEq for CacheKey {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind && self.steps == other.steps && self.source.same(&*other.source)
    }
}

impl Eq for CacheKey {}

impl Hash for CacheKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.kind.hash(state);
        self.source.hash_into(state);
        self.steps.hash(state);
    }
}

impl std::fmt::Debug for CacheKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.kind, self.source.json())
    }
}

/// DiskKey: the text naming an entry on disk: kind, source, revision, processing.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DiskKey(String);

impl DiskKey {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}
