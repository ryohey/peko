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

## Crates

| Crate | Use it for |
| --- | --- |
| `peko` | Typed image requests, loaders, resizing, and memory and disk caches |
| `peko-gpui` | A GPUI `Img` backed by the same pipeline |

`peko` doesn't depend on GPUI. Command-line tools, background jobs, and
tests use the same pipeline as the app.

## Features

| Feature | Adds |
| --- | --- |
| `png` (default) | PNG decoding, and PNG for stored images |
| `jpeg` (default) | JPEG decoding |
| `http` | URLs over HTTP and HTTPS with `UrlLoader`, using ureq |

For other data, see [cx-query](https://github.com/ryohey/cx-query).
