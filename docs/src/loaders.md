# Requests and loaders

## A request names an image

A request is a value of its own type. Its fields say which image it is,
and it's the cache key.

```rust,ignore
use peko::Source;
use serde::Serialize;
use std::path::PathBuf;

/// The picture `name` inside the archive at `archive`.
#[derive(Clone, PartialEq, Eq, Hash, Serialize)]
pub struct ArchivePicture {
    pub archive: PathBuf,
    pub name: String,
}

impl Source for ArchivePicture {
    const KIND: &'static str = "archive-picture";
}
```

`KIND` names the request type's entries on disk. Keep it when you rename
the Rust type. Change it, for example to `"archive-picture/2"`, when every
image of the kind should be made again. Serialization is part of the disk
key, so it has to be deterministic. Avoid hash maps in requests.

## A loader makes it

A loader is bound to a request type. It says where the source is, what
its revision is now, and how to load it.

```rust,ignore
use peko::{BoxError, Loader, LoadContext, Loaded, Revision};

pub struct ArchivePictures {
    archives: SharedArchives,
}

impl Loader<ArchivePicture> for ArchivePictures {
    fn revision(&self, request: &ArchivePicture) -> Revision {
        Revision::file(&request.archive)
    }

    fn load(&self, request: &ArchivePicture, cx: &LoadContext) -> Result<Loaded, BoxError> {
        let archive = self.archives.open(&request.archive)?;
        let texture = archive.texture(&request.name)?;
        Ok(Loaded::Image(texture.decode_near(cx.target)?))
    }
}
```

A load returns decoded pixels (`Loaded::Image`), encoded bytes
(`Loaded::Bytes`), or other requests to try (`Loaded::Alternatives`).

`cx.target` is the size of the first resize step. A source that can make
a small image cheaply, such as a texture's smaller mip, can use it.

A loader that takes a while can check `cx.is_cancelled()` between steps
and return early with any error once nobody waits for the image. That
error isn't kept as a failure. `UrlLoader` checks between chunks of the
body.

Register the loader once where the app is set up. Pass it what it needs
as fields.

```rust,ignore
let pipeline = Pipeline::builder()
    .disk(FileCache::new(cache_dir.join("peko"), 512 << 20))
    .build();
let pictures = pipeline.register(ArchivePictures { archives });
```

`register` returns an `Images<R>` handle for alternatives and
invalidation. The pipeline keeps one loader per request type, so two ways
of making an image are two request types.

## Revisions

The revision is part of the disk key. When a source changes, the disk
misses and the image is made again.

| Revision | Use it for |
| --- | --- |
| `Revision::file(path)` | A file's size and modification time |
| `Revision::version(v)` | A recipe you bump when the output changes |
| `Revision::fixed()` | Sources that never change, such as an immutable URL |
| `Revision::unknown()` | Memory only; never served from disk |

Combine them with `and`. The revision is read on the loader's lane, so a
`stat` never blocks a frame.

## Alternatives

A thumbnail that prefers a picture the source already has, and renders one
otherwise, is a request of its own whose load names the others.

```rust,ignore
impl Loader<RoomThumbnail> for Thumbnails {
    fn disk_policy(&self, _: &RoomThumbnail) -> DiskPolicy {
        DiskPolicy::Skip
    }

    fn load(&self, request: &RoomThumbnail, _: &LoadContext) -> Result<Loaded, BoxError> {
        let mut alternatives = Vec::new();
        if let Some(picture) = picture_of(&request.room) {
            alternatives.push(self.pictures.alternative(picture));
        }
        alternatives.push(self.renders.alternative(RoomRender { room: request.room.clone() }));
        Ok(Loaded::Alternatives(alternatives))
    }
}
```

Each alternative is a full request, cached under its own key with the
outer request's processing applied. The first image wins. If all of them
fail, the error lists each message.

## Lanes

Loads run on lanes, which are groups of threads. `Lane::IO` has four
threads for reading and decoding. Give work that must stay on one thread,
or that shouldn't crowd out reading, a lane of its own.

```rust,ignore
const RENDER: Lane = Lane::new("room-render", 1);

impl Loader<RoomRender> for Renders {
    fn lane(&self, _: &RoomRender) -> Lane {
        RENDER
    }

    fn revision(&self, request: &RoomRender) -> Revision {
        Revision::version(RECIPE).and(Revision::file(&request.scene_file))
    }

    fn load(&self, request: &RoomRender, cx: &LoadContext) -> Result<Loaded, BoxError> {
        VIEWPORT.with(|viewport| viewport.render(&request.room, cx.target))
    }
}

thread_local! {
    static VIEWPORT: Viewport = Viewport::new();
}
```

A renderer with one GPU context uses a lane of width 1, so it can keep the
context in a `thread_local`.

## Tips

- **Share heavy resources below the requests.** Requests are small, one
  per picture. Share what they read. Keeping an opened archive across
  loads took 39 pictures from 51–57 ms to 12–13 ms in total.
- **Don't cache images that change every frame.** A live preview gains
  nothing from a cache keyed by request.
