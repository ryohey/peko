# Caching

## The flow

```text
img(request) ─▶ memory ──hit──▶ draw
                  │ miss
                  ▼
        in flight for this key? ──yes──▶ join it
                  │ no
                  ▼
             lane (priority, newest first)
                  │
        revision ─▶ disk ─▶ load ─▶ process ─▶ store
```

- **Memory first.** `cached()` reads memory only, on the caller's thread,
  so a frame never touches the disk.
- **One load per key.** A second request for a key in flight joins the
  first.
- **Cancelled when nobody waits.** Dropping every `Task` of a load
  cancels it. A load that hasn't started is skipped. A download stops
  between chunks, and your own loader can stop early by checking
  `LoadContext::is_cancelled`. A cancelled load is neither cached nor kept
  as a failure. What a loader has already given is still decoded and
  cached, so a row that leaves the screen for a frame doesn't throw away a
  download.
- **Priority, then newest.** Within a lane, higher `Priority` goes first,
  then the most recent request. While scrolling, the rows just shown load
  first.
- **Prefetch.** `ask.prefetch()` loads at low priority without waiting.

## Processing is part of the key

`Resize` is a value. The same picture at 192×128 and at 64×64 are two
entries, each stored already resized.

```rust,ignore
pipeline.request(path).resize(Resize::cover(192, 128))
```

`Resize::contain` fits the image inside the size. `Resize::cover` fills
it.

## What's kept on disk

A loader's `disk_policy` decides.

| `DiskPolicy` | Keeps |
| --- | --- |
| `Processed` (default) | The resized image, encoded by the pipeline's encoder |
| `Original` | The bytes as loaded, processed again on each read |
| `Skip` | Nothing, for requests whose alternatives store themselves |

`Original` suits sources that are slow to fetch and quick to decode, such
as URLs. `Url` requests use it.

## Memory and disk storage

By default the pipeline keeps 128 MiB of decoded images in memory and
nothing on disk. Memory is a Moka cache (`MokaMemory`), except in the
browser, where Moka doesn't build and `LruMemory` takes its place.
`LruMemory` is available everywhere: one lock, least recently used out
first.

```rust,ignore
let pipeline = Pipeline::builder()
    .memory(MokaMemory::new(256 << 20))
    .disk(FileDisk::new(cache_dir.join("peko"), 512 << 20))
    .build();
```

`FileDisk` keeps one file per key, named by a BLAKE3 hash of the key.
Each file starts with the key's text, so you can read what it holds.
Files are written whole and renamed into place. Past the limit, the least
recently used files are removed until the folder is at three quarters of
the limit.

Both are traits, so you can bring your own storage. With the `png`
feature, stored images are PNGs with fast compression. Without it, they're
stored raw.

## Failures

A failed load is kept in memory, never on disk, and retried after 5
seconds. Until then the same request fails right away instead of loading
again every frame. Change the delay with `PipelineBuilder::retry_after`.

## Invalidation

Use the handle from `register` to forget images.

```rust,ignore
pictures.invalidate(|picture: &ArchivePicture| picture.archive == old_archive);
```

This drops matching images and failures from memory. On disk, a changed
revision already misses.
