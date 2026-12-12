//! Requests most apps need: files, bytes in hand and (with the `http`
//! feature) URLs.

use crate::{BoxError, Load, LoadContext, Loaded, Request, Revision};
use serde::{Serialize, Serializer};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;

/// An image file, known by its path; a changed file loads again.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct FilePath(pub PathBuf);

impl Request for FilePath {
    const KIND: &'static str = "peko/file";
}

/// Reads [`FilePath`]s.
#[derive(Debug, Clone, Copy, Default)]
pub struct FileLoader;

impl Load<FilePath> for FileLoader {
    fn revision(&self, request: &FilePath) -> Revision {
        Revision::file(&request.0)
    }

    fn load(&self, request: &FilePath, _: &LoadContext) -> Result<Loaded, BoxError> {
        Ok(Loaded::Bytes(std::fs::read(&request.0)?))
    }
}

/// Encoded bytes in hand, known by an id that names their content.
#[derive(Debug, Clone)]
pub struct Bytes {
    pub id: String,
    pub data: Arc<[u8]>,
}

impl PartialEq for Bytes {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Bytes {}

impl Hash for Bytes {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl Serialize for Bytes {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.id.serialize(serializer)
    }
}

impl Request for Bytes {
    const KIND: &'static str = "peko/bytes";
}

/// Decodes [`Bytes`].
#[derive(Debug, Clone, Copy, Default)]
pub struct BytesLoader;

impl Load<Bytes> for BytesLoader {
    fn revision(&self, _: &Bytes) -> Revision {
        Revision::fixed()
    }

    fn load(&self, request: &Bytes, _: &LoadContext) -> Result<Loaded, BoxError> {
        Ok(Loaded::Bytes(request.data.to_vec()))
    }
}

/// An image at a URL, taken to never change; its bytes are kept on disk.
/// Loaded by `UrlLoader` (feature `http`) or a loader over an app's own
/// HTTP client.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct Url(pub String);

impl Request for Url {
    const KIND: &'static str = "peko/url";
}

/// What can be asked for: any request, a URL string, a file path.
pub trait IntoRequest {
    type Request: Request;
    fn into_request(self) -> Self::Request;
}

impl<R: Request> IntoRequest for R {
    type Request = R;
    fn into_request(self) -> R {
        self
    }
}

impl IntoRequest for &str {
    type Request = Url;
    fn into_request(self) -> Url {
        Url(self.to_owned())
    }
}

impl IntoRequest for String {
    type Request = Url;
    fn into_request(self) -> Url {
        Url(self)
    }
}

impl IntoRequest for PathBuf {
    type Request = FilePath;
    fn into_request(self) -> FilePath {
        FilePath(self)
    }
}

impl IntoRequest for &std::path::Path {
    type Request = FilePath;
    fn into_request(self) -> FilePath {
        FilePath(self.to_path_buf())
    }
}

/// Fetches [`Url`]s over HTTP or HTTPS on a dedicated lane.
/// The default agent times out after 30 seconds per request.
#[cfg(feature = "http")]
#[derive(Debug, Clone)]
pub struct UrlLoader(ureq::Agent);

#[cfg(feature = "http")]
impl Default for UrlLoader {
    fn default() -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(30)))
            .build();
        Self::new(ureq::Agent::new_with_config(config))
    }
}

#[cfg(feature = "http")]
impl UrlLoader {
    pub fn new(agent: ureq::Agent) -> Self {
        Self(agent)
    }
}

#[cfg(feature = "http")]
impl Load<Url> for UrlLoader {
    fn lane(&self, _: &Url) -> crate::Lane {
        crate::Lane::new("http", 4)
    }

    fn revision(&self, _: &Url) -> Revision {
        Revision::fixed()
    }

    fn disk_policy(&self, _: &Url) -> crate::DiskPolicy {
        crate::DiskPolicy::Original
    }

    /// Reads the body in chunks of 64 KiB, stopping when the load is
    /// cancelled; at most 10 MiB, as `ureq` reads by default.
    fn load(&self, request: &Url, cx: &LoadContext) -> Result<Loaded, BoxError> {
        use std::io::Read;

        const LIMIT: u64 = 10 << 20;
        let mut response = self.0.get(&request.0).call()?;
        if !response.status().is_success() {
            return Err(format!("HTTP status {}", response.status()).into());
        }
        let mut body = response.body_mut().with_config().limit(LIMIT).reader();
        let mut bytes = Vec::new();
        let mut chunk = vec![0; 64 << 10];
        loop {
            if cx.is_cancelled() {
                return Err("cancelled".into());
            }
            match body.read(&mut chunk)? {
                0 => return Ok(Loaded::Bytes(bytes)),
                n => bytes.extend_from_slice(&chunk[..n]),
            }
        }
    }
}
