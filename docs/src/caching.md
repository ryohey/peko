# Caching

peko keeps images in two caches. A `MemoryCache` holds decoded images and
is read on the caller's thread, so a frame never waits on the disk. A
`DiskCache` holds encoded images and is read and written on a lane, so the
next launch doesn't load them again.

## Keys

A `CacheKey` is a source and the steps that process its image. Two
requests with equal keys share one load and one image; a different size
is a different key.

On disk, the key also takes the source's revision, so a changed file or a
bumped recipe misses on its own. That `DiskKey` is text you can read:
the source's kind, its value as JSON, its revision, and its steps.

## Memory

By default the pipeline keeps up to 128 MiB of decoded pixels in memory.

| Memory cache | Is | Default |
| --- | --- | --- |
| `MokaCache::new(bytes)` | A Moka cache, weighed by pixel bytes | Everywhere but the browser |
| `LruCache::new(bytes)` | One lock, least recently used out first | In the browser, where Moka doesn't build |

```rust,ignore
let pipeline = Pipeline::builder().memory(MokaCache::new(256 << 20)).build();
```

Both weigh an image by its pixels: a 1000×1000 image is about 4 MB. In
GPUI, the frames uploaded to the GPU are kept separately, up to the
limit in `peko_gpui::Config`. See [GPUI](gpui.md).

## Disk

There's no disk cache until you add one.

```rust,ignore
let pipeline = Pipeline::builder()
    .disk(FileCache::new(cache_dir.join("peko"), 512 << 20))
    .build();
```

`FileCache` keeps one file per key in a folder, named by a BLAKE3 hash of
the key. Each file starts with the key's text, so you can see what it
holds. Files are written whole under a temporary name and renamed into
place. A read marks a file used, and past the limit the least recently
used files are removed until the folder is at three quarters of the
limit. A read that fails for any reason is a miss.

What a source keeps on disk is up to its loader's `DiskPolicy`:

| `DiskPolicy` | Keeps |
| --- | --- |
| `Processed` (default) | The processed image, written by the pipeline's encoder |
| `Original` | The bytes as loaded, processed again on each read. URLs use it |
| `Skip` | Nothing |

A source whose revision is unknown is kept in memory only. See
[Revisions](loaders.md#revisions).

## Failures

A failed load is kept in memory, never on disk, and retried after 5
seconds. Until then the same key fails at once, so a broken image doesn't
load again every frame. Change the delay with
`PipelineBuilder::retry_after`.

## Invalidation

Use the typed handle from `register` to forget images in memory:

```rust,ignore
pictures.invalidate(|picture: &ArchivePicture| picture.archive == old_archive);
```

This drops the matching images and failures, at every size. On disk, a
changed revision already misses, so there's nothing to remove.

## Your own caches

`MemoryCache` and `DiskCache` are traits. Implement them to keep images
somewhere else, such as a shared cache in another process.

```rust,ignore
impl DiskCache for SharedStore {
    fn get(&self, key: &DiskKey) -> io::Result<Option<Vec<u8>>> {
        self.client.get(key.as_str())
    }

    fn put(&self, key: &DiskKey, bytes: &[u8]) -> io::Result<()> {
        self.client.put(key.as_str(), bytes)
    }
}
```

A `MemoryCache` has `get`, `put`, and `invalidate`, and is called from
any thread, including the UI thread, so keep it quick.
