# Coming from Kingfisher

Kingfisher's `kf.setImage(with:)` and `KFImage` load an image into a view
and cache it in memory and on disk. peko-gpui does the same for GPUI's
`img`. SDWebImage and Nuke map the same way.

## Names side by side

| Kingfisher | peko-gpui |
| --- | --- |
| `KFImage(url)`, `imageView.kf.setImage(with: url)` | `img(url).id(..)` |
| `.placeholder { .. }` | `.with_loading(..)` (GPUI's own) |
| `.onFailure { .. }`, a failure image | `.with_fallback(..)` (GPUI's own) |
| `DownsamplingImageProcessor(size:)` | `img_with(url, \|request\| request.resize(Resize::cover(w, h)))` |
| `ImageProcessor` | `impl Processor`, added with `request.process(..)` |
| `.downloadPriority(..)` | `img_with(url, \|request\| request.priority(Priority::High))` |
| `ImageCache.default` | the pipeline's `MemoryCache` and `DiskCache` |
| `diskStorage.config.sizeLimit` | `FileCache::new(dir, bytes)` |
| `.cacheMemoryOnly` | a pipeline without a disk, as `Pipeline::new()` is |
| `ImagePrefetcher(urls:).start()` | `pipeline.request(url).prefetch()` for each URL |
| `DownloadTask.cancel()`, `.cancelOnDisappear(true)` | nothing to call; see below |
| `KingfisherManager.shared.retrieveImage(with:)` | `pipeline.request(url).start()`, then await the `Task` |
| `ImageDataProvider` | a source type and `impl Loader<S>` |

## What's different

- **A source is a type.** Kingfisher keys images by URL or a provider's
  `cacheKey`. In peko, a source type of your own, such as a picture
  inside an archive, is the key. See [Sources and loaders](loaders.md).
- **Cancelling is automatic.** An image that is no longer drawn, because
  it scrolled out of a list or its view closed, lets go of its load. With
  no one else waiting, the load is skipped or the download stops. It's
  what `cancelOnDisappear` does, on by default.
- **Every image has an id.** GPUI keeps an image's loading state per
  element id, so give each `img` an `.id(..)`.
- **No transitions yet.** An image appears when it's ready.
- **Animated images show their first frame.** GIF and WebP decode, but
  don't play.
