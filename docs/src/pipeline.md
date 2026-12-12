# Pipeline

`Pipeline` loads, decodes, processes, and caches images. An app usually
makes one when it starts and asks it for every image.

```rust,ignore
let pipeline = Pipeline::new();
let image = pipeline.request("https://example.com/a.png").wait()?;
```

## What it holds

| Part | Default | Change it with |
| --- | --- | --- |
| Memory cache | 128 MiB of decoded images (`MokaCache`, or `LruCache` in the browser) | `memory` |
| Disk cache | None | `disk` |
| Decoders | One for each format feature, then `Raw` | `decoder` |
| Encoder | PNG with the `png` feature, `Raw` without | `encoder` |
| Loaders | `FileLoader`, `BytesLoader`, and `UrlLoader` with `http` | `register` |
| Lanes | Started at their first load, on peko's own threads | `lane`, `executor` |
| Failures | Kept in memory for 5 seconds | `retry_after` |

Each row has a page of its own: [Caching](caching.md),
[Image formats](formats.md), [Sources and loaders](loaders.md), and
[Lanes and priority](lanes.md).

## Make one

`Pipeline::new()` gives the defaults above. To change any of them, use
the builder:

```rust,ignore
use peko::{FileCache, MokaCache, Pipeline};
use std::time::Duration;

let pipeline = Pipeline::builder()
    .memory(MokaCache::new(256 << 20))
    .disk(FileCache::new(cache_dir.join("peko"), 512 << 20))
    .retry_after(Duration::from_secs(30))
    .build();
```

A `Pipeline` is a handle. Clones share the caches, the loaders, and the
loads in flight, so pass clones around rather than making a second
pipeline.

In GPUI, give the pipeline to `peko_gpui::init`, and get it back anywhere
with `peko_gpui::pipeline(cx)`.

## Ask it for an image

`pipeline.request(source)` makes a [`Request`](requests.md). Strings
become URLs and paths become files; any value of a `Source` type works
too. Without a loader for the source's type, the request fails with an
error that says what to register.

```rust,ignore
let task = pipeline.request(Path::new("photo.png")).resize(Resize::contain(192, 128)).start();
```

## Register loaders

A loader makes the images of one source type. `register` adds one and
returns `Images<S>`, the typed handle for that type:

```rust,ignore
let pictures: Images<ArchivePicture> = pipeline.register(ArchivePictures { archives });

pictures.request(picture).start();
pictures.invalidate(|picture| picture.archive == old_archive);
```

Registering a second loader for a type replaces the first. Find the
handle again later with `pipeline.images::<ArchivePicture>()`. See
[Sources and loaders](loaders.md).

## What happens on a request

```text
request ─▶ memory cache ──hit──▶ done
               │ miss
               ▼
     in flight for this key? ──yes──▶ join it
               │ no
               ▼
          lane (priority, then oldest first)
               │
     revision ─▶ disk cache ──hit──▶ decode ─▶ memory cache
               │ miss
               ▼
        loader ─▶ decoder ─▶ steps ─▶ disk cache and memory cache
```

1. **Memory.** The memory cache is read on the caller's thread. A hit, or
   a recent failure, finishes the request at once.
2. **Joining.** A load already in flight for the same key is joined, not
   started again.
3. **Lane.** The load waits on its loader's lane. Higher priority goes
   first, then the oldest, so loads of one priority run in the order
   they were asked for.
4. **Disk.** On the lane, the loader gives the source's revision, which
   is part of the disk key. A hit is decoded and kept in memory.
5. **Load.** Otherwise the loader runs. Bytes it gives go through the
   decoders, then the request's steps run in order.
6. **Store.** The result goes to memory, and to disk as the loader's
   `DiskPolicy` says. A failure is kept in memory only.

## Failures

A load that fails is kept as a failure for 5 seconds. Until then, the
same key fails at once instead of loading again every frame. Change the
delay with `retry_after`.

An `Error` has the source's kind, such as `peko/url`, and a message from
the loader, the decoder, or the pipeline. A load that fails because
nobody waits for it any more isn't kept as a failure.
