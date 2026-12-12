# peko

peko loads images by URL, path, or a type from your app. It shares
in-flight loads, keeps decoded images in memory, and can keep them on disk.

```rust,ignore
peko_gpui::img(RoomThumbnail { room }).id(("room", i)).size(px(64.))
```

The view names the image and keeps no loading state. Where the picture
comes from, how it's cached, which thread loads it, and what to fall back
on all live behind that value.

Inspired by Kingfisher, SDWebImage, and Nuke.

[Try the live demo](demo/index.html) in your browser. It scrolls through
10,000 images drawn with `peko-gpui` on GPUI's web platform.

## How it fits together

A **source** names an image: a URL, a file path, or a value of your own
type. A **request** asks the **pipeline** for that image, with the
**steps** that process it and a **priority**. Started, a request is a
**task**, which ends with the image or an error.

The pipeline finds the **loader** of the source's type and runs it on a
**lane**. A **decoder** turns the bytes it gives into pixels, the steps
process them, and the result is kept in the **memory cache** and, if you
add one, the **disk cache**. When nobody waits for a load any more, it
stops.

```text
Source ─▶ Request ─▶ Task ─▶ Outcome
            │
            ▼
         Pipeline: memory cache ─▶ lane ─▶ disk cache ─▶ Loader ─▶ Decoder ─▶ Steps
```

Each of these is a type with the same name: `Source`, `Request`, `Task`,
`Outcome`, `Pipeline`, `Loader`, `Lane`, `Decoder`, `Step`, `MemoryCache`,
and `DiskCache`. The pages that follow take them one at a time.

## Crates

| Crate | Use it for |
| --- | --- |
| `peko` | Sources, loaders, processing, and memory and disk caches |
| `peko-gpui` | A GPUI `Img` backed by the same pipeline |

`peko` doesn't depend on GPUI. Command-line tools, background jobs, and
tests use the same pipeline as the app.

Image formats are cargo features, so an app builds only the decoders it
uses. See [Image formats](formats.md).

For other data, see [cx-query](https://github.com/ryohey/cx-query).
