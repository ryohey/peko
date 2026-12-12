use crate::{Request, Revision, Step};
use std::any::Any;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// A request of any kind, compared and hashed as its own type.
trait AnyRequest: Any + Send + Sync {
    fn same(&self, other: &dyn AnyRequest) -> bool;
    fn hash_into(&self, state: &mut dyn Hasher);
    fn json(&self) -> String;
    fn as_any(&self) -> &dyn Any;
}

impl<R: Request> AnyRequest for R {
    fn same(&self, other: &dyn AnyRequest) -> bool {
        other.as_any().downcast_ref::<R>() == Some(self)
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

/// A request and the processing of its image: the key in memory and of
/// loads in flight.
#[derive(Clone)]
pub struct CacheKey {
    kind: &'static str,
    request: Arc<dyn AnyRequest>,
    steps: Arc<[Step]>,
}

impl CacheKey {
    pub(crate) fn new<R: Request>(request: R, steps: Arc<[Step]>) -> Self {
        Self {
            kind: R::KIND,
            request: Arc::new(request),
            steps,
        }
    }

    /// The [`crate::Request::KIND`] of the request.
    pub fn request_kind(&self) -> &'static str {
        self.kind
    }

    /// The request, if it is an `R`.
    pub fn request<R: Request>(&self) -> Option<&R> {
        self.request.as_any().downcast_ref()
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// The key on disk, with the sources' revision; None when it is unknown.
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
            self.request.json()
        )))
    }
}

impl PartialEq for CacheKey {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind && self.steps == other.steps && self.request.same(&*other.request)
    }
}

impl Eq for CacheKey {}

impl Hash for CacheKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.kind.hash(state);
        self.request.hash_into(state);
        self.steps.hash(state);
    }
}

impl std::fmt::Debug for CacheKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.kind, self.request.json())
    }
}

/// The text naming an entry on disk: kind, request, revision, processing.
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
