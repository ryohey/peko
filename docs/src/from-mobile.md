# Coming from expo-image and Kingfisher

If you have used expo-image, Kingfisher, SDWebImage, or Nuke, most ideas
carry over: a source names the image, memory and disk caches sit behind
it, and the same image is loaded once however many views show it.

## Names side by side

| expo-image / Kingfisher | peko-gpui |
| --- | --- |
| `<Image source={{uri}} />` | `img(uri).id(..)` |
| `contentFit="cover"` | `.object_fit(ObjectFit::Cover)` (GPUI's own) |
| `placeholder` (a smaller image) | `.with_loading(move \|\| img(thumb.clone()).into_any_element())` |
| `onError`, a fallback view | `.with_fallback(..)` (GPUI's own) |
| `recyclingKey` | `.id(..)`, unique among siblings |
| `cachePolicy="memory-disk"` | a pipeline built with `.disk(FileDisk::new(..))` |
| `Image.prefetch(urls)` | `pipeline.request(url).prefetch()` |
| `task.cancel()` (Kingfisher, Nuke) | drop the `Task`, or `task.cancel()` |
| `priority="high"` | `img_with(url, \|ask\| ask.priority(Priority::High))` |
| `DownsamplingImageProcessor` | `img_with(url, \|ask\| ask.resize(Resize::cover(w, h)))` |
| a custom data provider | a request type and `impl Load<R>` |

Get the pipeline anywhere with the app through `peko_gpui::pipeline(cx)`,
for example to prefetch the next page of a feed's avatars.

## What works without setup

`Pipeline::new()` already loads file paths and bytes. With the `http`
feature it loads URLs too, so `img("https://...")` works after
`peko_gpui::init`. PNG, JPEG, WebP, and GIF decode by default. To fetch URLs through
your app's own HTTP client, register a `Load<Url>` of your own; it
replaces the built-in one.

## What is different

- **Images have an id.** GPUI keeps an image's loading state per element
  id, so give every image an `.id(..)`.
- **Resizing is asked for.** expo-image downsamples to the view's size by
  itself. Here, ask for the size you draw (`Resize::cover(96, 96)` for an
  avatar) so memory and the disk cache hold small images.
- **No transitions or blurhash yet.** An image appears when it is ready.
- **Animated images show their first frame.** GIF and WebP decode, but
  don't play.
- **Cancelling takes no code.** An image that is no longer drawn, because
  it scrolled out of a list or its view closed, lets go of its load. With
  no one else waiting, the download stops. Views have no `cancel()` to
  call.
