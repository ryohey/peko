# peko design notes

[Back to the quick start](README.md).

peko is an image-loading library for Rust with typed sources, image
processing, and memory and disk caches. It is inspired by Kingfisher,
SDWebImage, and Nuke.

A view names the image it shows by a value and keeps no loading state:

```rust,ignore
peko_gpui::img(RoomThumbnail { room }).id(("room", i)).size(px(64.))
```

Where the picture comes from, how its cache key is made, which thread
loads it, what to fall back on and when to load it again all live behind
that value.

## Why it exists

### The UI only names the image

Image loading on mobile settled long ago. Kingfisher, SDWebImage and Nuke
spent a decade arriving at the same shape: a request, processing, a memory
cache over a disk cache, one load per key, failures handled in one place.
The view says "this image", and everything else is the loader's.

peko started from a design that got this wrong. A list of rooms needed
thumbnails, some read from the game's own pictures, some rendered. The
first cache worked and was fast, but the view code built the cache keys,
knew the game's paths, scheduled the loads, kept tickets and generation
counters, and decided when to fall back from a picture to a render. All of
it sat in the UI layer, and that was the design's fault, not the code's.

The layering it moved to:

- **A source** knows what it names: a typed value, its own cache key.
- **A request** asks for a source's image with the steps that process it
  and a priority; started, it is a task.
- **A loader**, bound to the source's type, knows how to make the image:
  where its files are, what their revision is now, which thread loads it,
  what to try instead.
- **The pipeline** runs the flow: memory, disk, load, process, store, one
  load per key.
- **The caches** keep decoded images in memory and encoded images on disk.
- **The view** only names a source and shows the state.

Each layer's type is named for its role: `Source`, `Request`, `Task`,
`Loader`, `Decoder`, `Processor`, `MemoryCache`, `DiskCache`, `Lane`. The
names follow Nuke's lead, where `ImagePipeline`, `ImageRequest` and
`ImageTask` say what they do.

Domain code (the code that knows a format or a game) defines sources and
loaders next to the data they read. The app registers the loaders once.
Views pass values.

### UI state taken elsewhere

A library is worth making on its own when it takes complex state off the
UI. peko takes loading, failure, retry, deduplication of the same load and
"which result is newest". What disappeared from the room list when it
moved onto peko was exactly that state: pending sets, tickets, a busy
flag, generation numbers.

Three things together make an image loader worth a crate of its own:

1. **The answer is mostly settled.** The mobile loaders converged on one
   design; there is little to invent.
2. **It does not depend on the state-management model.** Input decides
   output. The only contact with the UI framework is drawing, and that
   lives in `peko-gpui`.
3. **Without it, every app writes the same thing by hand.**

Navigation, "keep only the latest result" helpers and virtualized grids
looked like candidates too, but their right shape is still open in gpui
and tied to its entity model, so they stay in apps for now.

## Crates

| Crate | Holds | Depends on |
|---|---|---|
| `peko` | sources, requests, loaders, the pipeline, processing steps, memory and disk caches, codec traits | moka (not in the browser), blake3, serde; codecs and HTTP behind features |
| `peko-gpui` | `img`, built on gpui's `img(ImageSource::Custom)` | peko, gpui |

`peko` decodes PNG, JPEG, WebP and GIF by default, and BMP and ICO with
their features; each format is a feature, so an app can leave out the
ones it never sees. Enable the `http` feature to load
URLs with `UrlLoader` over `ureq`; it stays off by default so an app that
reads only files pulls in no HTTP client. GPUI support is in the separate `peko-gpui` crate, built on the `gpui`
crate that Zed publishes.

An integration
with a UI framework is a crate rather than a feature, so gpui's versions
never move peko's. `peko` itself knows nothing of gpui: loaders run on
threads of their own, tests run without a window, and command-line tools
use the same pipeline as the app.

## The five layers

1. **Sources are types.** A source is a value that names an image:
   `Clone + Eq + Hash + Serialize + Send + Sync + 'static`, with a stable
   `KIND` naming its disk entries. Code never builds or parses key strings.
2. **Loaders are bound by type.** `impl Loader<S> for MyLoader` gives the
   source's revision (what its files are now), its lane and how to
   load it. A load returns pixels, encoded bytes, or other sources to try in
   order (`Loaded::Alternatives`), each of its own kind. The pipeline keeps
   one loader per source type, so a source alone finds it; a source type
   names one set of images.
3. **Steps are values.** `Resize::cover(w, h)` and every other `Step` is
   `Eq + Hash + Serialize`, a `Processor` of the app's own by its id; the
   chain is part of the key. A load sees the
   target size, so a source can decode a small mip or render at that size.
4. **The pipeline runs the flow.** Memory, then (on a lane) revision, disk,
   load, process, store. One load per key at a time; a load nobody waits
   for any more is skipped before it starts, and a loader can stop once
   started by checking `LoadContext::is_cancelled`.
   Lanes are threads with a width; within a lane, higher priority first,
   then the oldest. Where threads don't start (the browser), a lane runs
   on an executor the app gives the pipeline, such as GPUI's.
5. **The caches are swappable.** `MemoryCache` holds decoded images (moka,
   or `LruCache` in the browser, weighed by bytes); `DiskCache` is a
   box of bytes per key (one file per
   key named by its BLAKE3 hash, the key's text in the file's header,
   written by renaming a whole temporary file, least recently used out past
   its limit). The pipeline's encoder chooses the format of stored images.
   Each kind stores processed images or original bytes; `Url` stores
   original bytes.

### Why sources are types

A key string is a second, untyped copy of the source. It drifts from the
value it names, collides when two features build the same string, and
makes invalidation a matter of string prefixes. A typed source is the
key itself: the compiler checks its fields, `Hash + Eq` keys memory and
in-flight loads, and its `Serialize` form (with `KIND`) keys the disk.
Invalidation takes a predicate over the type
(`images.invalidate(|r: &Room| r.install == old)`).

`KIND` names a source type's entries on disk. Keep it when the Rust type
is renamed; change it (`"room/2"`) to make every image of the kind again,
for example when the way it is drawn changes. Serialization must be
deterministic (no hash maps), because it is part of the disk key.

### Why loaders are bound by type

The pipeline keeps one loader per source type. A source alone finds its
loader, so the view never holds a handle, a loader or a closure. A source
type names one set of images: two ways of making an image are two source
types, which keeps a key from meaning different pixels depending on who
asked.

A loader is an ordinary value with fields, so what it needs (an archive
reader, a renderer, a client for data queries) is passed when it is
registered, once, where the app is set up.

### Why processing is part of the key

`Resize` is a value, and the chain of steps is part of the cache key: the
same picture at 192×128 and at 64×64 are two entries, each kept already
resized. A thumbnail grid then decodes small images from disk, not large
ones it has to shrink again.

The loader sees the first step's target size in `LoadContext::target`. A
source that can make a small image cheaply (a texture's smaller mip, a
renderer drawing at the tile's size) uses it instead of making a large one
to throw away.

## Use

### Load an image from a URL

Enable the `http` feature; the pipeline then loads URLs with
`UrlLoader`. PNG, JPEG, WebP and GIF decode by default.

```rust,no_run
use peko::Pipeline;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pipeline = Pipeline::new();
    let image = pipeline.request("https://example.com/photo.png").wait()?;
    println!("{} × {}", image.width(), image.height());
    Ok(())
}
```

Run the [complete example](crates/peko/examples/load_url.rs) with an image URL.

```sh
cargo run -p peko --features http --example load_url -- "$IMAGE_URL"
```

In GPUI, initialize with this pipeline and pass the URL to
`peko_gpui::img(url).id("photo")`. The pipeline shares the download for
the same URL and keeps the decoded image in memory. If you configure `FileCache`, it also
keeps the original bytes. Use a versioned URL when an image changes.

### Load a local file

Load a local PNG with the default memory cache and an optional disk cache.

```rust,no_run
use peko::{FileCache, Pipeline, Resize};
use std::path::{Path, PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pipeline = Pipeline::builder()
        .disk(FileCache::new(PathBuf::from("image-cache"), 512 << 20))
        .build();

    let image = pipeline
        .request(Path::new("photo.png"))
        .resize(Resize::contain(192, 128))
        .wait()?;
    println!("{} × {}", image.width(), image.height());
    Ok(())
}
```

In a GPUI app, call `peko_gpui::init(cx, pipeline)` with the configured
pipeline, then render an image using the same registered loader.

```rust,ignore
peko_gpui::img(Path::new("photo.png")).id("photo").size(px(64.))
```

`peko_gpui::img` returns gpui's own `Img`, so fit, rounding, loading and
fallback views stay gpui's. It takes sources (`IntoSource`), not gpui's
embedded assets or decoded images, which need no cache. A source type with
no loader registered fails with an error naming its kind.

`register` also returns the handle `Images<S>`, for loaders that name
alternatives (`images.alternative(source)`) and for invalidation.

### A source and its loader

A picture stored inside an archive, read through a shared reader:

```rust,ignore
use peko::{BoxError, Lane, Loader, LoadContext, Loaded, Source, Revision};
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

pub struct ArchivePictures {
    archives: SharedArchives, // opened archives, kept and shared
}

impl Loader<ArchivePicture> for ArchivePictures {
    fn revision(&self, picture: &ArchivePicture) -> Revision {
        Revision::file(&picture.archive)
    }

    fn load(&self, picture: &ArchivePicture, cx: &LoadContext) -> Result<Loaded, BoxError> {
        let archive = self.archives.open(&picture.archive)?; // opened once, shared
        let texture = archive.texture(&picture.name)?;
        Ok(Loaded::Image(texture.decode_near(cx.target)?))
    }
}
```

Registered once where the app is set up:

```rust,ignore
let pipeline = Pipeline::builder()
    .memory(MokaCache::new(256 << 20))
    .disk(FileCache::new(cache_dir.join("peko"), 512 << 20))
    .build();
let pictures = pipeline.register(ArchivePictures { archives });
```

### Alternatives

A thumbnail that prefers a picture the source already has and renders
one otherwise is a source of its own whose load names the others:

```rust,ignore
#[derive(Clone, PartialEq, Eq, Hash, Serialize)]
pub struct RoomThumbnail {
    pub room: RoomId,
}

impl Source for RoomThumbnail {
    const KIND: &'static str = "room-thumbnail";
}

pub struct Thumbnails {
    pictures: Images<ArchivePicture>,
    renders: Images<RoomRender>,
}

impl Loader<RoomThumbnail> for Thumbnails {
    /// The picture or render it comes to is kept on disk as itself.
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

Each alternative is a full request of its own kind: deduplicated, cached
and stored under its own key, with the outer request's processing applied.
The first image wins; when every alternative fails, the error lists each
one's message. When the outer kind stores processed images, the winner is
also stored under the outer key, so the next launch skips the choice.

### A renderer on its own lane

```rust,ignore
const RENDER: Lane = Lane::new("room-render", 1);

impl Loader<RoomRender> for Renders {
    fn lane(&self, _: &RoomRender) -> Lane {
        RENDER
    }

    fn revision(&self, render: &RoomRender) -> Revision {
        Revision::version(RECIPE).and(Revision::file(&render.scene_file))
    }

    fn load(&self, render: &RoomRender, cx: &LoadContext) -> Result<Loaded, BoxError> {
        VIEWPORT.with(|viewport| viewport.render(&render.room, cx.target))
    }
}

thread_local! {
    static VIEWPORT: Viewport = Viewport::new();
}
```

A renderer that owns one GPU context takes a lane of width 1, and can keep
its context in a `thread_local` because its loads always run on the same
thread. `RECIPE` is a version bumped when the way rooms are drawn changes,
which moves every render's disk key.

## Writing sources and loaders

- **Revision: what the sources are now.** It is part of the disk key, so
  a changed source misses on disk and is made again. `Revision::file`
  (path, size, modification time), `Revision::version(v)` (a recipe's
  version), `Revision::fixed()` (the value says it all: an immutable URL,
  bytes by id), combined with `and`. `Revision::unknown()` keeps the image
  in memory only: an image whose freshness cannot be told is never served
  from disk.
- **The revision runs on the lane**, not on the caller's thread, so a
  `stat` never blocks a frame.
- **Disk policy: what is kept on disk.** `Processed` (the default) keeps the
  resized image, encoded by the pipeline's encoder. `Original` keeps the
  bytes as loaded and processes them again on each read, for sources that
  are dear to fetch and cheap to decode, such as URLs. `Skip` keeps
  nothing, for sources whose alternatives store themselves.
- **Lanes: where it runs.** `Lane::IO` (four threads) reads and decodes.
  Work that must stay on one thread, or that should not crowd out reading,
  gets a lane of its own. Lanes start at their first load, or at build
  with `PipelineBuilder::lane`.
- **Share heavy resources below the sources.** Sources are fine-grained,
  one per picture; what they read underneath should be shared. Pictures
  stored in one large archive were first loaded by opening the archive
  for each picture. Sharing the opened archive in a cache and having each
  load cut out only its texture took 39 pictures from 51–57 ms to 12–13 ms
  in total (0.7–0.9 ms each). The source stays small; the cost is paid
  once underneath.
- **Images drawn every frame do not belong here.** A live portrait that
  changes each frame gains nothing from a cache keyed by source.
- **One source type, one set of images.** Two ways to make an image are
  two types, each with its own `KIND`.

## The flow

```text
img(source)  ─▶ memory ──hit──▶ draw
                  │ miss
                  ▼
        in flight for this key? ──yes──▶ join it
                  │ no
                  ▼
             lane (priority, then oldest first)
                  │
        revision ─▶ disk (processed) ─▶ disk (original) ─▶ load ─▶ process ─▶ store
                                                        │
                                                        └─ alternatives: each a request of its own
```

- **Memory first, on the caller's thread.** `Request::cached` reads memory
  only; a frame never touches the disk.
- **One load per key.** A second request for a key in flight joins the
  first load's `Task`.
- **Cancelled when nobody waits.** When every task of a load is dropped
  before its lane picks it up, the load is skipped. A started load is
  asked through `LoadContext::is_cancelled`: `UrlLoader` stops between
  chunks of the body, and a renderer can stop between passes. Whatever a
  loader has given is still decoded and cached, so a row that leaves the
  screen for one frame while scrolling does not throw away a download, a
  decode or a render. In GPUI the task lives in the element's state,
  which GPUI drops when the element is not drawn.
- **Priority, then the oldest.** Within a lane, higher `Priority` first,
  then the earliest request, so a view's images arrive in the order it
  drew them. While scrolling, the rows already scrolled past are dropped
  and skipped, so they don't hold up the rows just shown.
- **Prefetch.** `request.prefetch()` starts the load at low priority and
  detaches it, so it is cached without anyone waiting.

`Task` is the wait for one image: `wait()` blocks, `on_done(f)` calls back
on the thread that finishes it, `outcome()` peeks, `detach()` lets it
finish unwatched, and it is a future (`IntoFuture`) in any async runtime.

## Failures and freshness

A failed load is kept in memory with a retry time, never on disk; its error
keeps the kind and the source's message. A revision is part of the disk key,
so a changed source file misses. A source whose revision cannot be told is
kept in memory only.

The retry time is 5 s by default (`PipelineBuilder::retry_after`). Until then the
same key fails at once from memory instead of loading again in every
frame. `images.invalidate(|r| ..)` forgets the images in memory and the
failures of the sources that match.

## Disk cache

`FileCache` keeps one file per key in a folder:

- named by the first 32 hex digits of the key's BLAKE3 hash, `.peko`;
- starting with `PEKO_DS1`, the key's length and text, then the bytes, so a
  hash collision or a damaged file reads as a miss and is removed;
- written whole under a temporary name and renamed into place, so a
  reader never sees half a file and a crash leaves at most a temporary
  file, which a trim removes once it is ten minutes old;
- marked used on each read (its modification time), and past the limit
  the least recently used go, down to three quarters of the limit so the
  next writes do not trim again.

The disk key is the kind, the source's JSON, the revision and the
processing (or `original`), one per line. It is readable in the file's
header, which makes the cache easy to inspect.

`PEKO_RAW` is the uncompressed format (`Raw`): fast and large, always
available. With the `png` feature, stored images are PNGs with fast
compression; the decoders are asked in order (`PipelineBuilder::decoder` adds one
in front).

## Standard sources

`Url` (loaded by `UrlLoader` with feature `http`, or by a loader over the
app's own HTTP client; its bytes are kept on disk), `FilePath` (revision:
size and modification time), `Bytes` (an id and encoded bytes).

`IntoSource` lets a string stand for a `Url` and a path for a
`FilePath`: `img("https://example.com/a.png")`, `img(Path::new("a.png"))`.
Their kinds are `peko/url`, `peko/file` and `peko/bytes`.

## In gpui

`peko-gpui` draws through `ImageSource::Custom`. A frame asks memory only;
a miss starts the load once per key and notifies every view that drew it
when it is in. The images gpui draws are kept per key up to a byte limit and
released from the GPU when evicted.

Each image takes an `.id(..)`, unique among its siblings: gpui keeps an
`Img`'s loading state (its `with_loading` view, the wait for the load) in
element state, which only an element with an id has.

```rust,ignore
use gpui::*;
use peko_gpui::img; // shadows gpui::img from `use gpui::*`

peko_gpui::init(cx, pipeline);

img(RoomThumbnail { room }).id(("room", i)).size(px(64.))
img("https://example.com/a.png").id("avatar")
peko_gpui::img_with(room, |request| request.resize(Resize::cover(192, 128))).id(("tile", i))
```

- **gpui's own `Img`.** Sizing, `object_fit`, rounding, `with_loading`
  and `with_fallback` are written as with `gpui::img`. peko adds where the
  pixels come from and nothing else.
- **Views hold nothing.** No entity, handle or subscription: the view
  that drew the image is remembered with the key and notified once the
  load lands.
- **Drawn images have their own budget.** The BGRA frames gpui uploads
  are kept per key, least recently drawn out past 128 MiB by default
  (`Config::drawn_image_limit`), and dropped from the GPU when evicted. Decoded RGBA
  images stay in the pipeline's memory cache.
- **Why the id matters.** Without an id, gpui cannot keep the loading
  state, so a `with_loading` view never shows and nothing waits for the
  image. UI test tools that wait until "nothing is loading" then return
  before the image is in. Give every peko image an id.

## Compared with the mobile loaders

| Kingfisher / SDWebImage / Nuke | peko |
|---|---|
| `Source`, a URL | a typed `Source`; strings and paths through `IntoSource` |
| `ImageRequest` | `Request`: the source, its steps, a priority |
| `ImageTask`, `DownloadTask` | `Task`, cancelled when dropped |
| custom data providers | `impl Loader<S>`, bound by type |
| processors (`DownsamplingImageProcessor`, `ImageProcessing`) | `Resize` and `Processor` steps in the key; `LoadContext::target` for the source |
| memory cache + disk cache | `MemoryCache` (moka) + `DiskCache` (`FileCache`) |
| original vs processed on disk | `DiskPolicy::Original` / `DiskPolicy::Processed` |
| a placeholder image, alternative sources | `Loaded::Alternatives`; gpui's `with_loading` / `with_fallback` |
| download priority, prefetchers | `Priority`, lanes, `prefetch` |
| task coalescing, cancelling | one load per key; dropping every task cancels it |

gpui-query, which brings TanStack Query to gpui, keys by strings and
takes the fetch at the call site; with it the keys and the loading come
back into the view, which is what peko moves out. For data that is not an
image, see cx-query, a separate library in the same style.

## Next

What is left is mostly what the mobile loaders already have:

- **Prefetching for lists**: load a little past the visible range
  (`UICollectionViewDataSourcePrefetching`), given the range a virtual
  list shows.
- **Animated images**: GIF, APNG and animated WebP, frame by frame;
  today each shows its first frame.
- **Decoding small**: read a large image at the size shown instead of
  decoding it whole and shrinking it (ImageIO's thumbnails). `Resize`
  today decodes the whole image first; `LoadContext::target` already lets
  a source do better.
- **Memory pressure**: release memory caches when the system asks.
- **Placeholders**: blurhash or thumbhash shown while the image loads.
- **AVIF**, once it decodes without a native library.

## Development

Run `cargo test --workspace --all-features` from the repository root.
