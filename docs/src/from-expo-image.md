# Coming from expo-image

expo-image's `<Image>` names a source and leaves loading and caching to
the library. `peko_gpui::img` works the same way in GPUI.

## Names side by side

| expo-image | peko-gpui |
| --- | --- |
| `<Image source={{ uri }} />` | `img(uri).id(..)` |
| `contentFit="cover"` | `.object_fit(ObjectFit::Cover)` (GPUI's own) |
| `placeholder` (a smaller image) | `.with_loading(move \|\| img(thumb.clone()).into_any_element())` |
| `onError`, a fallback view | `.with_fallback(..)` (GPUI's own) |
| `recyclingKey` | `.id(..)`, unique among siblings |
| `cachePolicy="memory-disk"` | a pipeline built with `.disk(FileCache::new(..))` |
| `cachePolicy="memory"` | a pipeline without a disk, as `Pipeline::new()` is |
| `Image.prefetch(urls)` | `pipeline.request(url).prefetch()` for each URL |
| `priority="high"` | `img_with(url, \|request\| request.priority(Priority::High))` |
| `useImage(source)` | `pipeline.request(source).start()`, then await the `Task` |

Get the pipeline anywhere in the app with `peko_gpui::pipeline(cx)`, for
example to prefetch the avatars of a feed's next page.

## What's different

- **Every image has an id.** GPUI keeps an image's loading state per
  element id, so give each `img` an `.id(..)`. It plays the part of
  `recyclingKey`.
- **You ask for the size.** expo-image downsamples to the view by itself.
  Here, ask for the size you draw, such as `Resize::cover(96, 96)` for an
  avatar, so memory and the disk cache hold small images.
- **No transitions or blurhash yet.** An image appears when it's ready.
- **Animated images show their first frame.** GIF and WebP decode, but
  don't play.
- **Nothing to cancel.** An image scrolled out of a list stops its load
  when no other image waits for it.
