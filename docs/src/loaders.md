# Sources and loaders

A `Source` names one image. A `Loader` makes the images of one source
type. Together they're how peko reads anything: a URL, a file, a picture
inside an archive, or a render.

## Sources peko has

| Source | Names | Loader | Notes |
| --- | --- | --- | --- |
| `Url` | An image at a URL | `UrlLoader` | Needs the `http` feature. Not in the browser |
| `FilePath` | An image file | `FileLoader` | A changed file loads again |
| `Bytes { id, data }` | Encoded bytes you have | `BytesLoader` | `id` names the content and is the key |

All three loaders are registered when the pipeline is built. A string
becomes a `Url` and a path becomes a `FilePath`.

`UrlLoader` runs on a lane of its own, named `http`, with 4 threads. It
gives up after 30 seconds, reads at most 10 MiB, and keeps the bytes as
downloaded on disk. To use your own HTTP client, register a
`Loader<Url>` of your own in its place.

## Write a source

A source is a value of its own type. Its fields say which image it is, and
it's the cache key.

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

`KIND` names the type's entries on disk. Keep it when you rename the Rust
type. Change it, for example to `"archive-picture/2"`, when every image of
the kind should be made again.

The serialized value is part of the disk key, so it has to be the same
every time. Avoid hash maps in sources.

Keep sources small, one per picture, and put what they read in the
loader. Keeping an opened archive across loads took 39 pictures from
51–57 ms to 12–13 ms in total.

## Write a loader

A loader says how to load a source, what its inputs are now, which lane
to use, and what to keep on disk. Only `load` is required.

```rust,ignore
use peko::{BoxError, LoadContext, Loaded, Loader, Revision};

pub struct ArchivePictures {
    archives: SharedArchives,
}

impl Loader<ArchivePicture> for ArchivePictures {
    fn revision(&self, picture: &ArchivePicture) -> Revision {
        Revision::file(&picture.archive)
    }

    fn load(&self, picture: &ArchivePicture, cx: &LoadContext) -> Result<Loaded, BoxError> {
        let archive = self.archives.open(&picture.archive)?;
        let texture = archive.texture(&picture.name)?;
        Ok(Loaded::Image(texture.decode_near(cx.target)?))
    }
}
```

| Method | Says | Default |
| --- | --- | --- |
| `load` | How to make the image | Required |
| `revision` | What the source's inputs are now | Unknown: memory only |
| `lane` | Which lane loads it | `Lane::IO` |
| `disk_policy` | What to keep on disk | The processed image |

Every method runs on the loader's lane, never on the caller's thread, so
a `stat` or a read never blocks a frame.

Register the loader once where the app is set up, and pass it what it
needs as fields:

```rust,ignore
let pictures = pipeline.register(ArchivePictures { archives });
```

The pipeline keeps one loader per source type, so two ways of making an
image are two source types.

## What a load gives

| `Loaded` | Is | Then |
| --- | --- | --- |
| `Image(image)` | Decoded pixels | The steps run on it |
| `Bytes(bytes)` | Encoded bytes | The decoders read them, then the steps run |
| `Alternatives(list)` | Other sources to try | The first image wins |

Give bytes when the source is a file in a common format: the pipeline's
decoders read it, and with `DiskPolicy::Original` the bytes are what's
kept on disk.

## What a load knows

`LoadContext` tells the loader about the image wanted.

- **`cx.target`** is the size of the first step when it's a resize. A
  source that can make a small image cheaply, such as a texture's smaller
  mip or a renderer, can make it near that size. The resize still runs.
- **`cx.is_cancelled()`** is true once every task waiting on the load is
  gone. A loader that takes a while can check it between steps and
  return any error. That error isn't kept as a failure. `UrlLoader`
  checks between chunks of the body.

## Revisions

The revision is part of the disk key. When a source's inputs change, the
disk misses and the image is made again.

| Revision | Use it for |
| --- | --- |
| `Revision::file(path)` | A file, by its size and modification time |
| `Revision::version(v)` | A recipe whose version you bump when the output changes |
| `Revision::fixed()` | Sources that never change, such as an immutable URL |
| `Revision::unknown()` | Memory only; never read from or written to disk |

Combine them with `and`. The result is unknown if either is.

## What's kept on disk

| `DiskPolicy` | Keeps |
| --- | --- |
| `Processed` (default) | The processed image, written by the pipeline's encoder |
| `Original` | The bytes as loaded, processed again on each read |
| `Skip` | Nothing |

`Original` suits sources that are slow to fetch and quick to decode, such
as URLs. `Skip` suits a source whose alternatives keep their own images.

## Alternatives

A thumbnail that prefers a picture the app already has, and renders one
otherwise, is a source of its own whose load names the others.

```rust,ignore
impl Loader<RoomThumbnail> for Thumbnails {
    fn disk_policy(&self, _: &RoomThumbnail) -> DiskPolicy {
        DiskPolicy::Skip
    }

    fn load(&self, thumbnail: &RoomThumbnail, _: &LoadContext) -> Result<Loaded, BoxError> {
        let mut alternatives = Vec::new();
        if let Some(picture) = picture_of(&thumbnail.room) {
            alternatives.push(self.pictures.alternative(picture));
        }
        alternatives.push(self.renders.alternative(RoomRender { room: thumbnail.room.clone() }));
        Ok(Loaded::Alternatives(alternatives))
    }
}
```

`Images::alternative` makes each one from the typed handle of another
source type. Each alternative is loaded as a request of its own, under its
own key, with the steps of the request that asked. The first image wins.
If every alternative fails, the error lists each message.

## Tips

- **Don't cache images that change every frame.** A live preview gains
  nothing from a cache keyed by source. Draw it directly.
- **A loader that renders** usually wants a lane of its own. See
  [Lanes and priority](lanes.md).
