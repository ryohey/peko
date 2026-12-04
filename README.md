# peko

peko is an image-loading library for Rust with typed requests, image
processing, and memory and disk caches. It is inspired by Kingfisher,
SDWebImage, and Nuke.

## Crates

| Crate | Holds | Depends on |
|---|---|---|
| `peko` | requests, loaders, the pipeline, processors, memory and disk storage, codec traits | moka, blake3, serde; codecs and HTTP behind features |
| `peko-gpui` | `img`, built on gpui's `img(ImageSource::Custom)` | peko, gpui |

`peko` enables PNG support by default. Enable the `http` feature to use
`UrlLoader` over `ureq`. GPUI support is in the separate `peko-gpui` crate.

## The five layers

1. **Requests are types.** A request is a value that names an image:
   `Clone + Eq + Hash + Serialize + Send + Sync + 'static`, with a stable
   `KIND` naming its disk entries. Code never builds or parses key strings.
2. **Loaders are bound by type.** `impl Load<R> for MyLoader` gives the
   request's revision (what its source files are now), its lane and how to
   load it. A load returns pixels, encoded bytes, or other requests to try in
   order (`Loaded::Alternatives`), each of its own kind. The pipeline keeps
   one loader per request type, so a request alone finds it; a request type
   names one set of images.
3. **Processors are values.** `Resize { width, height, fit, upscale }` is
   `Eq + Hash + Serialize`; the chain is part of the key. A load sees the
   target size, so a source can decode a small mip or render at that size.
4. **The pipeline runs the flow.** Memory, then (on a lane) revision, disk,
   load, process, store. One load per key at a time; a request nobody waits
   for any more is skipped before it starts and finished once started.
   Lanes are threads with a width; within a lane, higher priority first,
   then the newest.
5. **Storage is swappable.** `MemoryStorage` holds decoded images (moka,
   weighed by bytes); `DiskStorage` is a box of bytes per key (one file per
   key named by its BLAKE3 hash, the key's text in the file's header,
   written by renaming a whole temporary file, least recently used out past
   its limit). The pipeline's encoder chooses the format of stored images.
   Each kind stores processed images or original bytes; `Url` stores
   original bytes.

## Use

Load a local PNG with the default memory cache and an optional disk cache.

```rust,no_run
use peko::{FileDisk, FileLoader, Pipeline, Resize};
use std::path::{Path, PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pipeline = Pipeline::builder()
        .disk(FileDisk::new(PathBuf::from("image-cache"), 512 << 20))
        .build();
    pipeline.register(FileLoader);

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
fallback views stay gpui's. It takes requests (`IntoRequest`), not gpui's
embedded assets or decoded images, which need no cache. A request type with
no loader registered fails with an error naming its kind.

`register` also returns the handle `Images<R>`, for loaders that name
alternatives (`images.alternative(request)`) and for invalidation.

## Failures and freshness

A failed load is kept in memory with a retry time, never on disk; its error
keeps the kind and the source's message. A revision is part of the disk key,
so a changed source file misses. A request whose revision cannot be told is
kept in memory only.

## Standard requests

`Url` (loaded by `UrlLoader` with feature `http`, or by a loader over the
app's own HTTP client; its bytes are kept on disk), `FilePath` (revision:
size and modification time), `Bytes` (an id and encoded bytes).

## In gpui

`peko-gpui` draws through `ImageSource::Custom`. A frame asks memory only;
a miss starts the load once per key and notifies every view that drew it
when it is in. The images gpui draws are kept per key up to a byte limit and
released from the GPU when evicted.

Each image takes an `.id(..)`, unique among its siblings: gpui keeps an
`Img`'s loading state (its `with_loading` view, the wait for the load) in
element state, which only an element with an id has.

## Development

Run `cargo test --workspace --all-features` from the repository root.
