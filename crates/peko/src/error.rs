use crate::Image;
use std::sync::Arc;

/// Error: why an image could not be had, by the source's kind and what
/// went wrong.
#[derive(Debug, Clone)]
pub struct Error {
    kind: &'static str,
    message: String,
}

impl Error {
    pub(crate) fn new(kind: &'static str, message: impl std::fmt::Display) -> Self {
        Self {
            kind,
            message: message.to_string(),
        }
    }

    /// The [`crate::Source::KIND`] of the source that failed.
    pub fn source_kind(&self) -> &'static str {
        self.kind
    }

    /// What went wrong, as the loader, decoder or pipeline said it.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)
    }
}

impl std::error::Error for Error {}

/// Outcome: a finished task's image, or why there is none.
pub type Outcome = Result<Arc<Image>, Arc<Error>>;
