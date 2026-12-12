//! Where images are kept: decoded in memory, as bytes on disk.

use crate::{CacheKey, DiskKey, Image};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Decoded images by key.
pub trait MemoryStorage: Send + Sync + 'static {
    fn get(&self, key: &CacheKey) -> Option<Arc<Image>>;
    fn put(&self, key: CacheKey, image: Arc<Image>);
    /// Drop the images whose keys `matches`.
    fn invalidate(&self, matches: Arc<dyn Fn(&CacheKey) -> bool + Send + Sync>);
}

/// Bytes by key.
pub trait DiskStorage: Send + Sync + 'static {
    fn get(&self, key: &DiskKey) -> io::Result<Option<Vec<u8>>>;
    fn put(&self, key: &DiskKey, bytes: &[u8]) -> io::Result<()>;
}

/// Memory storage in a Moka cache weighed by pixel bytes.
pub struct MokaMemory(moka::sync::Cache<CacheKey, Arc<Image>>);

impl MokaMemory {
    /// At most about `bytes` of pixels.
    pub fn new(bytes: u64) -> Self {
        Self(
            moka::sync::Cache::builder()
                .max_capacity(bytes)
                .weigher(|_, image: &Arc<Image>| {
                    u32::try_from(image.rgba().len().max(64)).unwrap_or(u32::MAX)
                })
                .support_invalidation_closures()
                .build(),
        )
    }
}

impl MemoryStorage for MokaMemory {
    fn get(&self, key: &CacheKey) -> Option<Arc<Image>> {
        self.0.get(key)
    }

    fn put(&self, key: CacheKey, image: Arc<Image>) {
        self.0.insert(key, image);
    }

    fn invalidate(&self, matches: Arc<dyn Fn(&CacheKey) -> bool + Send + Sync>) {
        // Only fails when closures were not enabled at build.
        self.0
            .invalidate_entries_if(move |key, _| matches(key))
            .ok();
    }
}

/// Files in a folder, one per key, named by the key's BLAKE3 hash. A file
/// is `PEKO_DS1`, the key's length (u32 little-endian) and text, then the
/// bytes; it is written whole under a temporary name and renamed into
/// place. A read marks the file used; past the size limit the least
/// recently used go.
pub struct FileDisk {
    dir: PathBuf,
    limit: u64,
    /// The files' total size, counted at the first write.
    used: Mutex<Option<u64>>,
}

const MAGIC: &[u8; 8] = b"PEKO_DS1";
/// Temporary files left by a writer that stopped are swept after this long.
const ABANDONED: Duration = Duration::from_secs(600);

impl FileDisk {
    /// Files in `dir` (made at the first write), at most `limit` bytes.
    pub fn new(dir: impl Into<PathBuf>, limit: u64) -> Self {
        Self {
            dir: dir.into(),
            limit,
            used: Mutex::new(None),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path(&self, key: &DiskKey) -> PathBuf {
        let hash = blake3::hash(key.as_str().as_bytes()).to_hex();
        self.dir.join(format!("{}.peko", &hash[..32]))
    }

    /// Remove the least recently used files until at most `target` bytes
    /// remain, and abandoned temporary files; the bytes that remain.
    pub fn trim(&self, target: u64) -> io::Result<u64> {
        let now = SystemTime::now();
        let mut files = Vec::new();
        for entry in std::fs::read_dir(&self.dir)? {
            let entry = entry?;
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            match path.extension().and_then(|e| e.to_str()) {
                Some("peko") => files.push((modified, meta.len(), path)),
                Some("tmp")
                    if now
                        .duration_since(modified)
                        .is_ok_and(|age| age > ABANDONED) =>
                {
                    std::fs::remove_file(&path).ok();
                }
                _ => {}
            }
        }
        let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
        files.sort_by_key(|(modified, _, _)| *modified);
        for (_, size, path) in files {
            if total <= target {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total -= size;
            }
        }
        Ok(total)
    }

    fn total(&self) -> io::Result<u64> {
        let mut total = 0;
        for entry in std::fs::read_dir(&self.dir)? {
            let entry = entry?;
            if entry.path().extension().is_some_and(|e| e == "peko") {
                total += entry.metadata()?.len();
            }
        }
        Ok(total)
    }

    /// Count a write of `size` bytes over `replaced`, trimming past the limit.
    fn count(&self, size: u64, replaced: u64) -> io::Result<()> {
        let mut used = self.used.lock().unwrap_or_else(|e| e.into_inner());
        let total = match *used {
            Some(total) => (total + size).saturating_sub(replaced),
            None => self.total()?,
        };
        // Trim well below the limit so the next writes do not trim again.
        *used = Some(if total > self.limit {
            self.trim(self.limit / 4 * 3)?
        } else {
            total
        });
        Ok(())
    }
}

impl DiskStorage for FileDisk {
    fn get(&self, key: &DiskKey) -> io::Result<Option<Vec<u8>>> {
        let path = self.path(key);
        let mut file = match File::open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let Some(data) = stored_data(&bytes, key) else {
            // Another key's file (a hash collision) or a damaged one.
            std::fs::remove_file(&path).ok();
            return Ok(None);
        };
        let data = data.to_vec();
        // Mark the file used, for eviction.
        if let Ok(file) = File::options().write(true).open(&path) {
            file.set_modified(SystemTime::now()).ok();
        }
        Ok(Some(data))
    }

    fn put(&self, key: &DiskKey, bytes: &[u8]) -> io::Result<()> {
        static WRITES: AtomicU64 = AtomicU64::new(0);
        std::fs::create_dir_all(&self.dir)?;
        let path = self.path(key);
        let temp = path.with_extension(format!(
            "{}-{}.tmp",
            std::process::id(),
            WRITES.fetch_add(1, Ordering::Relaxed)
        ));
        let written = (|| {
            let mut file = File::create(&temp)?;
            let text = key.as_str().as_bytes();
            let length = u32::try_from(text.len()).map_err(io::Error::other)?;
            file.write_all(MAGIC)?;
            file.write_all(&length.to_le_bytes())?;
            file.write_all(text)?;
            file.write_all(bytes)?;
            drop(file);
            let size = std::fs::metadata(&temp)?.len();
            let replaced = std::fs::metadata(&path).map_or(0, |meta| meta.len());
            std::fs::rename(&temp, &path)?;
            Ok((size, replaced))
        })();
        match written {
            Ok((size, replaced)) => self.count(size, replaced),
            Err(error) => {
                std::fs::remove_file(&temp).ok();
                Err(error)
            }
        }
    }
}

/// The data of a file stored under `key`.
fn stored_data<'a>(bytes: &'a [u8], key: &DiskKey) -> Option<&'a [u8]> {
    let rest = bytes.strip_prefix(MAGIC)?;
    let length = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
    let text = rest.get(4..4 + length)?;
    (text == key.as_str().as_bytes()).then(|| &rest[4 + length..])
}

impl std::fmt::Debug for MokaMemory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MokaMemory")
            .field("entries", &self.0.entry_count())
            .field("bytes", &self.0.weighted_size())
            .finish()
    }
}

impl std::fmt::Debug for FileDisk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileDisk")
            .field("dir", &self.dir)
            .field("limit", &self.limit)
            .finish_non_exhaustive()
    }
}
